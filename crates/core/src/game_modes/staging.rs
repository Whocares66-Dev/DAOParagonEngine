//! How a conversation is staged and filmed: the dialogue mode's rules (`GameModeDialog`, the exe's 0x0068D270 to 0x006913E0), as
//! numbers and choices with no engine in them. The app (crates/paragon/src/conversation/) keeps the camera's transform, the
//! bones, the movement controllers and the systems; each rule here names the function that decides it.
//!
//! Read 2026-11-05 (the conversation-staging spec, checked by a second reader): the exe films a line two ways and no other,
//! the fixed close-up of its speaker for a line with no cut ([`dialogue_shot`], recomputed every frame) and the line's cut's
//! own camera; and the only body turn of a conversation is the owner's, at its start ([`entry_steps`]).
//!
//! The close-up's figures are `PlaceDialogueCamera`'s (0x0068D4B0) constants, read: a swing's cosine and sine (15 degrees'),
//! the 0.9 m, a field of view of 40 degrees over the aspect, 0.06 m, and the look target's nudge (`s_nudgeScale`, 1 - cos 2
//! degrees, and sin 2 degrees) ([`SHOT_SWING_COS`], [`SHOT_SWING_SIN`], [`SHOT_DISTANCE`], [`SHOT_FOV`], [`SHOT_DROP`],
//! [`SHOT_NUDGE_SCALE`], [`SHOT_NUDGE_SIN`]). The exe holds no angle for either turn, only these. Checked against the running game (2026-11-05, Redcliffe, Ladder/Slot_11, a no-cut line of Murdock's
//! through `BeginConversation`, 1280x720): the camera within 0.4 mm of the rig's pose, its direction to four places, its field
//! of view 22.5 exactly (the test `a_line_is_shot_as_the_running_game_shot_it`). The pause at the start is the owner's slot
//! 0xB0 called as (1, 1.0, -1.0, 1) (`BeginConversation` 0x006913E0: 0x0069177E `fld [0x00ae2e00]`, 0x00691797 `fld1`,
//! 0x0069179C `push 1`, 0x00691786 `mov edx, [eax+0xb0]`, 0x0069179E `call edx`), [`EntryStep::PlayPause`].

use crate::game::combat::perception::distance_2d;
use crate::math::Vec3;
/// A line's timer is its voice's (or cut's) length less this (`s_replyLeadSeconds`, 0x00C01810), none below 0
/// (`ShowLine` 0x0068E250's common tail).
pub const LINE_LEAD: f32 = 0.3;
/// A NoVOIngame line's length (`s_noVoiceLineSeconds`, 0x00C01814).
pub const NO_VOICE_SECONDS: f32 = 1.0;
/// The seconds `Skip` is ignored after a lone empty reply was taken by the mode's update (`+0x258 = 1.0`, 0x0068DF4A and
/// 0x0068DEA4 of `GameModeDialog::Update` 0x0068DDD0).
pub const SKIP_LOCKOUT: f32 = 1.0;

/// The close-up's distance from a creature speaker's eyes, metres (`PlaceDialogueCamera` 0x0068D4B0: the float at 0x00AF91D0
/// handed to `Vector3::Scale3` 0x008D8B00, 0x0068D62E).
pub const SHOT_DISTANCE: f32 = 0.9;
/// The share of the speaker's facing (no partner) or of a placeable's way to the partner the close-up stands at (the double
/// at 0x00B0E1F8, `FLD` at 0x0068D525 and 0x0068D662): each float times it on the x87 stack, rounded to a float.
pub const SHOT_SCALE: f64 = 0.9;
/// The close-up is swung about z from the line to the partner by a turn of this cosine (0x0068D4B0: the double at
/// 0x00B0E1E8, `FLD` at 0x0068D6CA; 15 degrees').
pub const SHOT_SWING_COS: f64 = 0.965_925_8;
/// The swing's sine (the double at 0x00B0E1E0, `FLD` at 0x0068D6D8).
pub const SHOT_SWING_SIN: f64 = 0.258_819_04;
/// The look target is nudged from the eyes by this much of the swung offset (`s_nudgeScale` 0x00C34DB0, set once from the
/// float at 0x00B0E1D8, 0x0068D7A3; 1 - cos 2 degrees) and by [`SHOT_NUDGE_SIN`] of it turned a quarter: the way back
/// from the camera turned 2 degrees.
pub const SHOT_NUDGE_SCALE: f32 = 0.000_609_159_47;
/// The nudge's sine (the double at 0x00B0E1D0, `FLD` at 0x0068D7D5; sin 2 degrees).
pub const SHOT_NUDGE_SIN: f64 = 0.034_899_496;
/// The camera looks this far below the eyes, metres (0x0068D4B0: the double at 0x00B0E1F0 taken off the look target's z,
/// `FSUB` at 0x0068D6AE).
pub const SHOT_DROP: f64 = 0.06;
/// The close-up's vertical field of view over the aspect, degrees (0x0068D4B0: the double 40 at 0x00AF70C8 over the
/// renderer's aspect, `FDIVR` at 0x0068D750; 22.5 at 16:9).
pub const SHOT_FOV: f32 = 40.0;

/// A line with no cut whose speaker exists: 1.0 for a NoVOIngame line (0x0068E944), else the speaker's voice length as
/// `GetVoiceLength` answers it just after the voice was played (0x0068E959; [`voice_length`], 0 where no voice plays): what
/// `ShowLine` 0x0068E250 writes to the line's timer before its common tail takes the lead off ([`LineTimer::show`]).
pub fn line_length(voice: f32, no_vo: bool) -> f32 {
    if no_vo { NO_VOICE_SECONDS } else { voice }
}

/// A line cut's length for its timer: the cut's run time (the player's +0x8, 0x0068E5F4), or 1.0 where the cut plays until its
/// voice completes (+0x11C, 0x0068E5CB) and the line is NoVOIngame (0x0068E5DB): what `ShowLine` 0x0068E250 writes to the line's
/// timer before its common tail takes the lead off ([`LineTimer::show`]).
pub fn cut_line_length(run_time: f32, play_until_vo: bool, no_vo: bool) -> f32 {
    if play_until_vo && no_vo {
        NO_VOICE_SECONDS
    } else {
        run_time
    }
}

/// The line's timer, `GameModeDialog` +0x2C4: the seconds until the line's replies are offered, below 0 once they are (the
/// offer writes -1.0, 0x00AE2E00). Zero from the constructor (0x00691011) and `ResetConversationState` (0x0068F420).
///
/// - `ShowLine` (0x0068E250) writes the line's length ([`line_timer`]'s or [`cut_line_length`]'s) and its common tail takes
///   [`LINE_LEAD`] off, none below 0 (0x0068EC1F). A slideshow's line (the conversation forced, +0x20D, 0x0068E485) and a line
///   whose speaker object does not exist (0x0068E728) write no length: the tail takes the lead off what the timer held.
/// - `GameModeDialog::Update` (0x0068DDD0) offers at once when the line's cut has finished and the timer is not below 0
///   (0x0068DE8E), and at its tail counts a timer that is not below 0 down by the frame (0x0068E1DD), offering once it is 0 or
///   less (0x0068E1FD).
/// - `Skip` (0x0068DC10) offers at once a timer that is not below 0.
///
/// So the replies are offered exactly while the timer is below 0, and each offer happens once per line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineTimer(f32);

/// What the offer writes to the timer (`fld [0x00AE2E00]`, -1.0, at 0x0068E215 and 0x0068DEA8).
const OFFERED: f32 = -1.0;

impl LineTimer {
    /// `ShowLine`: the line's length, or `None` to keep what the timer held (a slideshow's line, a missing speaker), less the
    /// lead, none below 0 (0x0068EBFC-0x0068EC3D).
    pub fn show(&mut self, length: Option<f32>) {
        let length = length.unwrap_or(self.0);
        let left = length - LINE_LEAD;
        self.0 = if 0.0 < left { left } else { 0.0 };
    }

    /// Whether the line's replies have been offered.
    pub fn offered(&self) -> bool {
        self.0 < 0.0
    }

    /// The seconds left before the offer (below 0 once offered).
    pub fn seconds(&self) -> f32 {
        self.0
    }

    /// An offer now where none was made (the cut finished, 0x0068DE8E; `Skip`, 0x0068DCE6): true where this one offers.
    pub fn offer(&mut self) -> bool {
        if self.offered() {
            return false;
        }
        self.0 = OFFERED;
        true
    }

    /// The update's tail (0x0068E1C7): a timer not below 0 runs down by the frame's seconds, and offers once it is 0 or less
    /// (0x0068E1FD); true where this one offers.
    pub fn tick(&mut self, dt: f32) -> bool {
        if self.offered() {
            return false;
        }
        self.0 -= dt;
        if self.0 > 0.0 {
            return false;
        }
        self.0 = OFFERED;
        true
    }
}

/// The close-up of a line with no cut: where the camera stands and the direction it looks, from the speaker's feet `at`, in
/// the game's space (z up) (`GameModeDialog::PlaceDialogueCamera` 0x0068D4B0). `facing` is the speaker's facing vector (object
/// +0x130); `eyes` a creature speaker's eyes in its model (`CCCreature::EyesLocal` 0x006A1BF0, [`eyes_local`]), `None` for
/// anything else; `partner` the camera partner's feet ([`partner_is`]), `None` for no partner.
///
/// - With a partner, the offset from the feet is a creature's eyes turned by its facing (`Quaternion::FromYawPitchRoll` of the
///   facing's `ToAngle` and `Elevation`, no roll, normalised, 0x0068D54E-0x0068D576; `RotateVector` 0x0068D5A0), anything
///   else's `(0, 0, 1)`. The way to the partner's feet is taken on the flat, the offset's xy off it (`SUBPS` at 0x0068D619 and
///   0x0068D621): a creature stands [`SHOT_DISTANCE`] along it made unit (`Vector3::Normalized` 0x00451A30, one too short the
///   unit x), anything else [`SHOT_SCALE`] of the way.
/// - With none, the offset is zero, eyes or not, and the camera [`SHOT_SCALE`] of the facing out (0x0068D523-0x0068D53F).
///
/// That is swung about z by [`SHOT_SWING_COS`] and [`SHOT_SWING_SIN`], its z kept (0x0068D6BF-0x0068D6F0), and the camera
/// stands at the feet plus the offset, plus the swung way (`ADDPS` at 0x0068D6C3 and 0x0068D714). The exe gives the rig a look
/// target, the speaker plus an offset (`CameraRig::StartLookAt`, 0x0068D802): the offset's xy nudged by [`SHOT_NUDGE_SCALE`]
/// of the swung way and [`SHOT_NUDGE_SIN`] of it turned a quarter, its z [`SHOT_DROP`] low (0x0068D6AE, 0x0068D7B5-0x0068D7F5).
/// The look answered is the way the rig aims, the speaker plus that offset less the camera (the rig's look-at,
/// camera_rig.rs). The x87 sums are rounded to a float once each, as the exe stores them.
pub fn dialogue_shot(at: Vec3, facing: Vec3, eyes: Option<Vec3>, partner: Option<Vec3>) -> (Vec3, Vec3) {
    let scale = |a: f32| (f64::from(a) * SHOT_SCALE) as f32;
    let (off, v) = match partner {
        Some(p) => {
            let off = match eyes {
                Some(e) => {
                    let turn =
                        crate::math::Quat::from_yaw_pitch_roll(facing.to_angle(), facing.elevation(), 0.0).normalize();
                    turn.rotate(e)
                }
                None => Vec3::new(0.0, 0.0, 1.0),
            };
            let d = Vec3::new(p.x - at.x - off.x, p.y - at.y - off.y, 0.0);
            let v = if eyes.is_some() {
                d.normalized() * SHOT_DISTANCE // CALL 0x00451A30 at 0x0068D641, Scale3 at 0x0068D64F
            } else {
                Vec3::new(scale(d.x), scale(d.y), 0.0)
            };
            (off, v)
        }
        None => (Vec3::ZERO, Vec3::new(scale(facing.x), scale(facing.y), scale(facing.z))),
    };
    let (vx, vy) = (f64::from(v.x), f64::from(v.y));
    let swung = Vec3::new(
        (vx * SHOT_SWING_COS - vy * SHOT_SWING_SIN) as f32,
        (vx * SHOT_SWING_SIN + vy * SHOT_SWING_COS) as f32,
        v.z,
    );
    let from = (at + off) + swung;
    let (sx, sy) = (f64::from(swung.x), f64::from(swung.y));
    let nudge = f64::from(SHOT_NUDGE_SCALE);
    let target = Vec3::new(
        (nudge * sx + sy * SHOT_NUDGE_SIN + f64::from(off.x)) as f32,
        (sy * nudge - sx * SHOT_NUDGE_SIN + f64::from(off.y)) as f32,
        (f64::from(off.z) - SHOT_DROP) as f32,
    );
    (from, (at + target) - from)
}

/// The nodes `CCCreature::EyesLocal` (0x006A1BF0) looks up in the creature's model, by name in lower case, in the order it asks:
/// `eye_Left` and `eye_Right`, then `LeftEye` and `RightEye`, then `Head`.
pub const EYE_NODES: [&str; 5] = ["eye_left", "eye_right", "lefteye", "righteye", "head"];

/// The creature's eyes in model space (`CCCreature::EyesLocal` 0x006A1BF0): the midpoint of the bind places of `eye_Left` and
/// `eye_Right` (0x006A1DAB, each the translation of the node's bind matrix, `GetBindMatrices` 0x0055DD70, times unit w), where
/// either is missing the midpoint of `LeftEye` and `RightEye`, where either is missing the place of `Head` (0x006A1E90), and
/// where there is none (0, 0, 1.75). `bind` answers for a node by its name in lower case.
pub fn eyes_local(bind: impl Fn(&str) -> Option<Vec3>) -> Vec3 {
    let middle = |a: &str, b: &str| {
        let (a, b) = (bind(a)?, bind(b)?);
        // The midpoint of each axis (the exe halves each sum).
        let (Vec3 { x: ax, y: ay, z: az }, Vec3 { x: bx, y: by, z: bz }) = (a, b);
        Some(Vec3::new(ax.midpoint(bx), ay.midpoint(by), az.midpoint(bz)))
    };
    middle("eye_left", "eye_right")
        .or_else(|| middle("lefteye", "righteye"))
        .or_else(|| bind("head"))
        // The default height is the float 0x00B0F44C (1.75).
        .unwrap_or(Vec3::new(0.0, 0.0, 1.75))
}

/// The close-up's vertical field of view, degrees, for the renderer's aspect (`40 / aspect`, 0x0068D4B0).
pub fn dialogue_fov(aspect: f32) -> f32 {
    SHOT_FOV / aspect
}

/// The camera partner (`GetCameraPartner` 0x0068D270): the controlled creature, unless it owns the conversation, and then the
/// hero (`GetHeroCreature` 0x0068CFA0: the party's +0x1F8). `None` where there is no controlled creature to be the partner
/// (an invalid id): the hero is the partner then.
pub fn partner_is(controlled: u32, owner: u32, hero: u32, invalid: u32) -> u32 {
    if controlled != invalid && controlled != owner {
        controlled
    } else {
        hero
    }
}

/// A lone empty reply: the offered replies are one, and it is the "continue" (id -1, or a line with no text). The mode's update
/// takes it by itself when the line is over (0x0068DDD0), and the same test holds for the cut line's (+0x1B4 aside).
pub fn lone_reply(offered: usize, first_empty: bool) -> bool {
    offered == 1 && first_empty
}

/// What `Skip` does with the replies (`HandleMessage_SkipDialogMessage` 0x0068DC10): there are replies and the first is empty
/// (the vector not empty; the test is on the first reply alone, 0x0068DD20): it is taken, TakeReply (0x0068D8F0) at once, with no
/// lockout.
pub fn skip_takes_reply(offered: usize, first_empty: bool) -> bool {
    offered > 0 && first_empty
}

/// The post-skip lockout (`+0x258`): set to [`SKIP_LOCKOUT`] by the update's own taking of a lone continue, run down by the frame,
/// and `Skip` returns at once while it is above 0 (0x0068DC3A), as a reply chosen does (`HandleMessage_SelectResponseMessage`
/// 0x0068D050 tests it before `QueueReply`, 0x0068D0A6).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lockout(f32);

impl Lockout {
    /// A lone continue taken by the update (0x0068DEA4, 0x0068DF4A).
    pub fn start(&mut self) {
        self.0 = SKIP_LOCKOUT;
    }

    /// A frame's seconds, as the update subtracts them (0x0068DE0C) while the mode is not finished.
    pub fn tick(&mut self, dt: f32) {
        self.0 -= dt;
    }

    /// Whether `Skip` and a reply chosen are ignored now.
    pub fn locked(&self) -> bool {
        self.0 > 0.0
    }

    /// The seconds left (+0x258 itself), as `HandleMessage_SelectResponseMessage` compares them with 0 (0x0068D0A6).
    pub fn left(&self) -> f32 {
        self.0
    }
}

/// A line's voice length (`AnimBase::GetVoiceLength` 0x00A5D4D0, which `ShowLine` 0x0068E250 reads into the line's timer): the
/// face animation's duration (`face_duration`) while the speaker's face player is playing one, else the sound's length where
/// its event is playing, else 0.
pub fn voice_length(face: Option<f32>, sound: Option<f32>) -> f32 {
    face.or(sound).unwrap_or(0.0)
}

/// Whether a voice has finished (`AnimBase::IsVoiceFinished` 0x00A5D440): its sound is not playing (or there is none) and the
/// speaker's face player is not playing an animation (or there is no face player).
pub fn voice_finished(sound_playing: bool, face_playing: bool) -> bool {
    !sound_playing && !face_playing
}

/// What `GameModeDialog::Update` does each frame of a line with no cut, from the offered replies, the speaker's voice and
/// the update's state (0x0068DDD0): a lone empty reply of a speaker that has a voice, once that has finished, is queued
/// (`QueueReply(0)`, taken at the next update) and the skip lockout started; with other replies a finished voice has the
/// movie told (`GUI::InvokeConversationOnNPCLineFinished` 0x0068CC60), on every such frame; a speaker with no voice does
/// neither.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceEnd {
    Nothing,
    TakeContinue,
    TellMovie,
}

pub fn voice_end(lone: bool, has_voice: bool, finished: bool) -> VoiceEnd {
    match (has_voice && finished, lone) {
        (false, _) => VoiceEnd::Nothing,
        (true, true) => VoiceEnd::TakeContinue,
        (true, false) => VoiceEnd::TellMovie,
    }
}

/// The previous speaker's face reset at once when its voice is stopped, `GameModeDialog` +0x2C9 (`StopVoice`'s `cancelFade`,
/// 0x00A5D360, which `TakeReply` 0x0068D973 and `ShowLine` 0x0068E250 pass; `CancelFadeOut` 0x0084E790 writes -1.0 to the
/// face player's fade). Its life: zero from the constructor (0x00690E70) and at each entry (`Enter` 0x0068FE40, 0x0068FE70);
/// set by a Skip that is not ignored (0x0068DC67); cleared again by that Skip's last path, where it sought no skip marker
/// and took no reply (0x0068DDA3); and so left set by a Skip that sought a marker or took the empty continue, for every later
/// stop until a Skip that does neither.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CancelFade(bool);

impl CancelFade {
    /// `Enter`: a new conversation.
    pub fn enter(&mut self) {
        self.0 = false;
    }

    /// A Skip that was not ignored (not finished, not within the lockout).
    pub fn skip(&mut self) {
        self.0 = true;
    }

    /// The Skip's last path: it sought no marker and took no reply.
    pub fn skip_took_nothing(&mut self) {
        self.0 = false;
    }

    /// Whether a voice stopped now has its face reset at once.
    pub fn resets_face(&self) -> bool {
        self.0
    }
}

/// Whether a line's start sends EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86): a line with no cut whose speaker is a creature that
/// exists (`ShowLine` 0x0068E250's no-cut branch; the cut-bound path sends it at each bind instead). Once per such line, to the
/// module, from the speaker, delivered at once (`AIMaster::DeliverNow(speaker, module, 10, event)`).
pub fn sends_enters_dialogue(line_has_cut: bool, speaker_is_creature: bool) -> bool {
    !line_has_cut && speaker_is_creature
}

/// The event's number.
pub const EVENT_CREATURE_ENTERS_DIALOGUE: i32 = 86;

/// A step of the dialogue mode's entry (`BeginConversation` 0x006913E0), in the order it is done.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntryStep {
    /// The controlled creature's movement controller to state 0 (`SetState(0)`, at step 5).
    StopControlled,
    /// The owner's commands cleared, hard (`ForScript_ClearAllCommands(1, 1)`).
    ClearCommands,
    /// The owner plays the pause, row 1, speed 1.0, blend code -1.0: the weight jumps (`CCCreature::Play` 0x006AA7E0).
    PlayPause,
    /// The owner's movement controller idle at once (`HardStop` 0x00A63AF0).
    HardStop,
    /// The owner turned on its feet toward this direction (`SetDesiredFacing` 0x00A638B0, the standing turn, no snap).
    Face(Vec3),
}

/// What the dialogue mode's entry does to the people in it: the controlled creature stopped, and, with the owner and the camera
/// partner both existing, the owner's commands cleared, the pause played, the controller hard-stopped, and the owner turned to
/// the partner. The partner is not turned. The owner standing on the partner faces +x (`Normalized`'s fallback).
pub fn entry_steps(controlled: bool, owner: Option<Vec3>, partner: Option<Vec3>) -> Vec<EntryStep> {
    let mut steps = Vec::new();
    if controlled {
        steps.push(EntryStep::StopControlled);
    }
    if let (Some(o), Some(p)) = (owner, partner) {
        steps.extend([EntryStep::ClearCommands, EntryStep::PlayPause, EntryStep::HardStop]);
        // `Vector3::Normalized` (0x00451A30, 0x00451A61 `test ah, 0x41; jp`) answers (1, 0, 0) for a squared length of 1e-6 or
        // less, and `SetDesiredFacing` turns the owner to what it is given (0x006917D6): standing on the partner it faces +x.
        steps.push(EntryStep::Face((p - o).normalized()));
    }
    steps
}

/// How far one creature update turns a creature that has `angle` degrees to go (`MovementController::TurnTowardMovement`
/// 0x00A63B20, every update of a standing turn, state 4): at most `dt` seconds' worth of 180 degrees per (0.4 - 0.28 |angle| / 180)
/// seconds (doubles 0x00AE7128, 0x00B596E8), never past the angle; the sign of `angle` is kept.
pub fn turn_step(angle: f32, dt: f32) -> f32 {
    let most = dt * 180.0 / (0.4 - 0.28 * angle.abs() / 180.0);
    angle.clamp(-most, most)
}

/// The degrees the owner of a conversation still has to turn when its line's cut binds it, after the creature updates (`dt`
/// seconds each) that ran between `BeginConversation` (0x006913E0: `SetDesiredFacing` 0x00A638B0, state 4) and the bind, which
/// `HardStop`s its controller (`BindLookAt` 0x007F2460 -> `MovementController::HardStop` 0x00A63AF0 -> `SetState(0)`) and
/// so ends the turn where it stands. `GameModeController::Update` (0x00641F90) switches the mode, updates the world's creatures
/// and only then the mode, whose update binds the cut's actors (`CutscenePlayer::Update` 0x007E3D30, state 1), so at least
/// one creature update comes first. A line with no cut binds no one: the turn goes on to its end.
pub fn turn_left_at_bind(angle: f32, updates: &[f32]) -> f32 {
    updates.iter().fold(angle, |left, &dt| left - turn_step(left, dt))
}

/// The area's stage entry a line's cut stands on: of those with the line's name, the nearest to the party leader in xy, the z
/// term zeroed (`CCArea::FindNearestNamedEntry` 0x0067CDD0, `fldz; fmul` at 0x0067CEB6). The leader is the party's +0x1E8
/// (`SetStageByTag` 0x007D2AA0), not the hero. The distance is the rounded one [`distance_2d`] measures (the squares summed
/// on the x87 stack and stored as a float, 0x0067CEBC, `_CIsqrt` stored as a float, 0x0067CEC9), so two entries whose roots
/// round alike are equals. An entry is taken only strictly nearer than the best so far (`test ah, 0x41` at 0x0067CEE1), the
/// best starting at [`NO_ENTRY_YET`]: the first of equals, and none at that distance or past it.
pub fn nearest_entry_xy(entries: &[Vec3], leader: Vec3) -> Option<usize> {
    let mut best = (None, NO_ENTRY_YET);
    for (i, e) in entries.iter().enumerate() {
        let far = distance_2d(*e, leader);
        if far < best.1 {
            best = (Some(i), far);
        }
    }
    best.0
}

/// The distance `FindNearestNamedEntry` starts its search from, the float at 0x00AF0D18 (0x0067CDDC): `f32::MAX`.
const NO_ENTRY_YET: f32 = f32::MAX;

/// An area's StageList entry as `CCArea::ReadAreaFields` (0x00682A70) keeps it (`CCArea.StageEntry`, 0x50 bytes at +0x6A0):
/// its XYZPosition at +0, its XYZWOrientation's `Quaternion::GetYAxis` at +0xC (the quaternion itself is not kept), its Tag
/// at +0x18. The TemplateResRef with ".stg" appended at +0x34 is never empty, so its length (+0x48), which `SetStageByTag`
/// tests (0x007D2B8C), is 0 only in `FindNearestNamedEntry`'s static no-entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageEntry<'a> {
    pub tag: &'a str,
    pub at: Vec3,
    pub facing: Vec3,
}

/// `CutscenePlayer::SetStageByTag` (0x007D2AA0): the stage a line's cut is set on, its place and its turn about z, or `None`
/// for the exe's false (nothing set, 0x007D2C7D). An empty stage name fails first, at the speaker's place or not (0x007D2AED).
/// - At the speaker's place (+0x11D): the speaker's position, facing the way from it to the party leader (+0x1E8's creature,
///   `SUBPS` at 0x007D2B60) made unit by `Vector3::Normalized` (0x00451A30, (1, 0, 0) at 1e-6 squared or under); a missing
///   speaker fails (0x007D2B43) without falling back to the entries.
/// - Else the entry of the exact name nearest the leader ([`nearest_entry_xy`], `CCArea::FindNearestNamedEntry` 0x0067CDD0),
///   none failing (0x007D2B90): its position and its facing vector.
///
/// The turn is `Vector3::ToAngle`'s degrees of the facing (0x004EE570, atan2(-x, y), so only its ground bearing counts) times
/// the double at 0x00AF14C0 rounded to a float (0x007D2BDB), `Quaternion::FromAxisAngle` about (0, 0, 1) (0x004CBC40).
pub fn set_stage_by_tag(
    stage: &str,
    at_speaker: bool,
    entries: &[StageEntry],
    leader: Vec3,
    speaker: Option<Vec3>,
) -> Option<(Vec3, crate::math::Quat)> {
    if stage.is_empty() {
        return None;
    }
    let (at, facing) = if at_speaker {
        let speaker = speaker?;
        (speaker, (leader - speaker).normalized())
    } else {
        let named: Vec<&StageEntry> = entries.iter().filter(|e| e.tag == stage).collect();
        let places: Vec<Vec3> = named.iter().map(|e| e.at).collect();
        let e = named[nearest_entry_xy(&places, leader)?];
        (e.at, e.facing)
    };
    let radians = crate::math::angle::degrees_to_radians(facing.to_angle());
    Some((at, crate::math::Quat::from_axis_angle(Vec3::Z, radians)))
}

#[cfg(test)]
mod tests {
    use super::*;

    mod set_stage_by_tag_tests {
        use super::super::*;
        use crate::math::Quat;
        use crate::math::angle::{DEGREES_PER_RADIAN, RADIANS_PER_DEGREE};

        fn entry(tag: &str, at: Vec3, facing: Vec3) -> StageEntry<'_> {
            StageEntry { tag, at, facing }
        }

        /// The turn the exe makes of a bearing atan2(-x, y) in radians: `ToAngle`'s float radians times the double at
        /// 0x00AF0E50, a float; times the double at 0x00AF14C0, a float; `FromAxisAngle` about z of it.
        fn exe_turn(minus_x: f32, y: f32) -> [f32; 4] {
            let degrees = (f64::from(f64::from(minus_x).atan2(f64::from(y)) as f32) * DEGREES_PER_RADIAN) as f32;
            let radians = (f64::from(degrees) * RADIANS_PER_DEGREE) as f32;
            let (s, c) = (f64::from(radians) * 0.5).sin_cos();
            [0.0, 0.0, s as f32, c as f32]
        }

        /// 0x007D2AE9: an empty name fails at the speaker's place and with an untagged entry alike.
        #[test]
        fn an_empty_stage_name_fails_either_way() {
            let entries = [entry("", Vec3::X, Vec3::Y)];
            assert_eq!(set_stage_by_tag("", true, &entries, Vec3::ZERO, Some(Vec3::X)), None);
            assert_eq!(set_stage_by_tag("", false, &entries, Vec3::ZERO, Some(Vec3::X)), None);
        }

        /// 0x007D2B43: no speaker fails, the entry of the name notwithstanding.
        #[test]
        fn a_missing_speaker_fails_without_falling_back_to_the_entries() {
            let entries = [entry("st", Vec3::X, Vec3::Y)];
            assert_eq!(set_stage_by_tag("st", true, &entries, Vec3::ZERO, None), None);
        }

        /// 0x007D2B49: the stage stands at the speaker, not at an entry of the name.
        #[test]
        fn at_the_speaker_the_stage_stands_at_the_speaker() {
            let entries = [entry("st", Vec3::new(9.0, 9.0, 9.0), Vec3::Y)];
            let speaker = Vec3::new(1.0, 2.0, 3.0);
            let (at, _) = set_stage_by_tag("st", true, &entries, Vec3::ZERO, Some(speaker)).unwrap();
            assert_eq!(at, speaker);
        }

        /// 0x007D2B60: the way is leader less speaker; along +y it is no turn, along -x (2 m, made unit) a quarter turn.
        #[test]
        fn at_the_speaker_the_stage_faces_the_leader() {
            let speaker = Vec3::new(1.0, 1.0, 0.0);
            let (_, turn) = set_stage_by_tag("st", true, &[], Vec3::new(1.0, 4.0, 0.0), Some(speaker)).unwrap();
            assert_eq!(turn.to_array(), [0.0, 0.0, 0.0, 1.0]);
            let (_, turn) = set_stage_by_tag("st", true, &[], Vec3::new(-1.0, 1.0, 0.0), Some(speaker)).unwrap();
            assert_eq!(turn.to_array(), exe_turn(1.0, 0.0));
        }

        /// `Vector3::Normalized` 0x00451A30: a way of 1e-6 squared or under is (1, 0, 0), ToAngle -90 degrees, even
        /// where the leader is a hair along +y (which would be no turn).
        #[test]
        fn a_leader_on_the_speaker_faces_along_x() {
            let speaker = Vec3::new(1.0, 1.0, 0.0);
            for leader in [speaker, Vec3::new(1.0, 1.0005, 0.0)] {
                let (_, turn) = set_stage_by_tag("st", true, &[], leader, Some(speaker)).unwrap();
                assert_eq!(turn.to_array(), exe_turn(-1.0, 0.0), "{leader:?}");
            }
        }

        /// `FindNearestNamedEntry` 0x0067CDD0: the exact tag, nearest the leader in xy with z left out, the first of equals.
        #[test]
        fn the_entry_is_the_named_one_nearest_the_leader_in_xy() {
            let leader = Vec3::ZERO;
            let entries = [
                entry("other", Vec3::new(0.1, 0.0, 0.0), Vec3::Y),
                entry("ST", Vec3::new(0.2, 0.0, 0.0), Vec3::Y),
                entry("st", Vec3::new(3.0, 0.0, 0.0), Vec3::Y),
                entry("st", Vec3::new(1.0, 0.0, 100.0), Vec3::Y),
                entry("st", Vec3::new(2.0, 0.0, 0.0), Vec3::Y),
            ];
            let (at, _) = set_stage_by_tag("st", false, &entries, leader, None).unwrap();
            assert_eq!(at, Vec3::new(1.0, 0.0, 100.0));
            let ties = [
                entry("st", Vec3::new(0.0, 2.0, 0.0), Vec3::Y),
                entry("st", Vec3::new(2.0, 0.0, 0.0), Vec3::Y),
            ];
            let (at, _) = set_stage_by_tag("st", false, &ties, leader, None).unwrap();
            assert_eq!(at, Vec3::new(0.0, 2.0, 0.0));
        }

        /// 0x007D2B8C: no entry of the name is false, with entries of other names or none.
        #[test]
        fn no_entry_of_the_name_fails() {
            let entries = [entry("other", Vec3::X, Vec3::Y)];
            assert_eq!(set_stage_by_tag("st", false, &entries, Vec3::ZERO, Some(Vec3::X)), None);
            assert_eq!(set_stage_by_tag("st", false, &[], Vec3::ZERO, None), None);
        }

        /// 0x007D2B9B, 0x007D2BB2: the entry's place, and only its facing's ground bearing: a pitched `GetYAxis` is no turn.
        #[test]
        fn an_entry_stage_is_its_place_turned_by_its_facing_bearing() {
            let at = Vec3::new(4.0, 5.0, 6.0);
            let pitched = Quat::from_axis_angle(Vec3::X, 0.5).y_axis();
            let (got, turn) = set_stage_by_tag("st", false, &[entry("st", at, pitched)], Vec3::ZERO, None).unwrap();
            assert_eq!(got, at);
            assert_eq!(turn.to_array(), [0.0, 0.0, 0.0, 1.0]);
            let west = Vec3::new(-1.0, 0.0, 0.0);
            let (_, turn) = set_stage_by_tag("st", false, &[entry("st", at, west)], Vec3::ZERO, None).unwrap();
            assert_eq!(turn.to_array(), exe_turn(1.0, 0.0));
        }

        /// 0x007D2BD6 to 0x007D2BF5: ToAngle's float degrees, back to radians by the double at 0x00AF14C0 as a float,
        /// `FromAxisAngle` about z: (0, 0, sin a/2, cos a/2), here for a bearing that is no round quarter.
        #[test]
        fn the_turn_is_from_axis_angle_of_the_exe_degrees() {
            let facing = Vec3::new(-0.3, 0.7, 0.2);
            let (_, turn) =
                set_stage_by_tag("st", false, &[entry("st", Vec3::ZERO, facing)], Vec3::ZERO, None).unwrap();
            assert_eq!(turn.to_array(), exe_turn(0.3, 0.7));
        }

        /// 0x007D2C02: success hands the place and turn on.
        #[test]
        fn success_is_some_place_and_turn() {
            let at = Vec3::new(1.0, 0.0, 0.0);
            let got = set_stage_by_tag("st", false, &[entry("st", at, Vec3::Y)], Vec3::ZERO, None);
            assert!(matches!(got, Some((p, _)) if p == at));
        }

        /// `FindNearestNamedEntry` 0x0067CF60: the entry handed back is the area's own, the nearest of the name among others
        /// of other names; the stage takes that one's place and facing, not a neighbour's.
        #[test]
        fn the_stage_takes_the_chosen_entrys_own_place_and_facing() {
            let west = Vec3::new(-1.0, 0.0, 0.0);
            let entries = [
                entry("other", Vec3::new(0.5, 0.0, 0.0), Vec3::Y),
                entry("st", Vec3::new(5.0, 0.0, 0.0), Vec3::Y),
                entry("other", Vec3::new(1.0, 0.0, 0.0), Vec3::Y),
                entry("st", Vec3::new(0.0, 3.0, 7.0), west),
            ];
            let (at, turn) = set_stage_by_tag("st", false, &entries, Vec3::ZERO, None).unwrap();
            assert_eq!(at, Vec3::new(0.0, 3.0, 7.0));
            assert_eq!(turn.to_array(), exe_turn(1.0, 0.0));
        }
    }

    /// 0x0067CEBC, 0x0067CEC9, 0x0067CEE1: the distance is the root of the float sum, rounded to a float, and only a strictly
    /// smaller one replaces the best. The second entry's squared distance is 1 against the first's 1 + 2^-23, but both roots
    /// round to 1, so the first is kept.
    #[test]
    fn entries_whose_rounded_distances_tie_keep_the_first() {
        let y = 2f64.powf(-11.5) as f32;
        let entries = [Vec3::new(1.0, y, 0.0), Vec3::new(1.0, 0.0, 0.0)];
        assert_eq!(nearest_entry_xy(&entries, Vec3::ZERO), Some(0));
        let reversed = [entries[1], entries[0]];
        assert_eq!(nearest_entry_xy(&reversed, Vec3::ZERO), Some(0));
    }

    /// 0x0067CDDC: the best starts at the float at 0x00AF0D18; an entry that far (its rounded distance is no nearer) is
    /// never taken, alone or before a nearer one.
    #[test]
    fn an_entry_no_nearer_than_the_start_is_never_taken() {
        let far = Vec3::new(NO_ENTRY_YET, 0.0, 0.0);
        assert_eq!(nearest_entry_xy(&[far], Vec3::ZERO), None);
        assert_eq!(nearest_entry_xy(&[far, Vec3::X], Vec3::ZERO), Some(1));
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
    }

    /// A model's nodes by name in lower case, each at its bind place: what `EyesLocal` reads through the node's slot 0x24.
    fn nodes(names: Vec<(&'static str, Vec3)>) -> impl Fn(&str) -> Option<Vec3> {
        move |n| names.iter().find(|x| x.0 == n).map(|x| x.1)
    }

    /// 0x006A1D94 to 0x006A1E28: with `eye_Left` and `eye_Right` both found, the eyes are their midpoint, each axis's sum halved.
    #[test]
    fn eyes_local_is_the_midpoint_of_eye_left_and_eye_right() {
        let bind = nodes(vec![
            ("eye_left", Vec3::new(-0.5, 0.25, 1.5)),
            ("eye_right", Vec3::new(0.5, 0.75, 1.75)),
        ]);
        assert_eq!(eyes_local(bind), Vec3::new(0.0, 0.5, 1.625));
    }

    /// 0x006A1CE9: with `eye_Left` and `eye_Right` both found, the other pair and `Head` are not asked.
    #[test]
    fn eyes_local_ignores_the_other_nodes_when_eye_left_and_eye_right_are_found() {
        let bind = nodes(vec![
            ("eye_left", Vec3::new(-1.0, 0.0, 2.0)),
            ("eye_right", Vec3::new(1.0, 0.0, 2.0)),
            ("lefteye", Vec3::new(9.0, 9.0, 9.0)),
            ("righteye", Vec3::new(7.0, 7.0, 7.0)),
            ("head", Vec3::new(5.0, 5.0, 5.0)),
        ]);
        assert_eq!(eyes_local(bind), Vec3::new(0.0, 0.0, 2.0));
    }

    /// 0x006A1CE5, 0x006A1CEF to 0x006A1D84: with either of `eye_Left` and `eye_Right` missing, the eyes are the midpoint of
    /// `LeftEye` and `RightEye`, over `Head`.
    #[test]
    fn eyes_local_falls_back_to_lefteye_and_righteye() {
        for missing in ["eye_left", "eye_right"] {
            let mut all = vec![
                ("eye_left", Vec3::new(9.0, 9.0, 9.0)),
                ("eye_right", Vec3::new(9.0, 9.0, 9.0)),
                ("lefteye", Vec3::new(-1.0, 1.0, 1.5)),
                ("righteye", Vec3::new(2.0, 0.0, 2.5)),
                ("head", Vec3::new(5.0, 5.0, 5.0)),
            ];
            all.retain(|x| x.0 != missing);
            assert_eq!(eyes_local(nodes(all)), Vec3::new(0.5, 0.5, 2.0), "{missing} missing");
        }
    }

    /// 0x006A1CEF, 0x006A1D3E: the second pair's lookups replace both of the first's, so one eye of each pair is no pair and
    /// the eyes fall to `Head`.
    #[test]
    fn eyes_local_never_pairs_one_eye_of_each_name() {
        let bind = nodes(vec![
            ("eye_left", Vec3::new(-1.0, 0.0, 2.0)),
            ("righteye", Vec3::new(1.0, 0.0, 2.0)),
            ("head", Vec3::new(0.0, 0.25, 1.5)),
        ]);
        assert_eq!(eyes_local(bind), Vec3::new(0.0, 0.25, 1.5));
        let bind = nodes(vec![
            ("eye_right", Vec3::new(1.0, 0.0, 2.0)),
            ("lefteye", Vec3::new(-1.0, 0.0, 2.0)),
        ]);
        assert_eq!(eyes_local(bind), Vec3::new(0.0, 0.0, 1.75));
    }

    /// 0x006A1E79 to 0x006A1EC1: with neither pair whole, the eyes are `Head`'s bind place, all three axes of it.
    #[test]
    fn eyes_local_falls_back_to_the_head() {
        let bind = nodes(vec![
            ("lefteye", Vec3::new(1.0, 1.0, 1.0)),
            ("head", Vec3::new(0.125, 0.25, 1.5)),
        ]);
        assert_eq!(eyes_local(bind), Vec3::new(0.125, 0.25, 1.5));
    }

    /// 0x006A1EC3 to 0x006A1ED3: with neither pair nor `Head`, the eyes are (0, 0, 1.75), the float at 0x00B0F44C.
    #[test]
    fn eyes_local_with_no_nodes_is_the_default_height() {
        let bind = nodes(vec![
            ("eye_left", Vec3::new(1.0, 1.0, 1.0)),
            ("righteye", Vec3::new(2.0, 2.0, 2.0)),
        ]);
        assert_eq!(eyes_local(bind), Vec3::new(0.0, 0.0, 1.75));
    }

    /// 0x006A1C2F, 0x006A1C3D, 0x006A1C4E: a creature with no model or no nodes answers no node, so its eyes are the default.
    #[test]
    fn eyes_local_with_no_model_is_the_default_height() {
        assert_eq!(eyes_local(|_| None), Vec3::new(0.0, 0.0, 1.75));
    }

    /// 0x00461FD0, 0x004D3730: a node's place is its bind matrix times unit w, its translation, whatever its rotation; and
    /// `EyesLocal` asks for nothing but the nodes of [`EYE_NODES`].
    #[test]
    fn eyes_local_reads_each_bind_matrix_times_unit_w() {
        let asked = std::cell::RefCell::new(Vec::new());
        eyes_local(|n| {
            asked.borrow_mut().push(n.to_owned());
            None
        });
        assert!(asked.borrow().iter().all(|n| EYE_NODES.contains(&n.as_str())));
        let turned = crate::math::Quat {
            x: 0.0,
            y: 0.0,
            z: 1.0,
            w: 0.0,
        };
        let bind = crate::math::Mat4::from_quaternion_translation(turned, Vec3::new(0.25, -0.5, 1.5));
        let [x, y, z, _] = bind.multiply_vector4([0.0, 0.0, 0.0, 1.0]);
        assert_eq!(
            eyes_local(|n| (n == "head").then_some(Vec3::new(x, y, z))),
            Vec3::new(0.25, -0.5, 1.5)
        );
    }

    /// 0x0068D4B0: from the eyes, 0.9 m toward the partner's feet, swung 15 degrees; looking back at the eyes, 6 cm low, 2
    /// degrees off.
    #[test]
    fn a_line_is_shot_from_the_speakers_eyes_toward_the_partners_feet() {
        let eyes = Vec3::new(0.0, 0.0, 1.7);
        let (from, look) = dialogue_shot(
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            Some(eyes),
            Some(Vec3::new(5.0, 0.0, 0.0)),
        );
        let turned = 15f32.to_radians();
        assert!(close(from, Vec3::new(0.9 * turned.cos(), 0.9 * turned.sin(), 1.7)));
        let aim = 17f32.to_radians();
        assert!(close(look, Vec3::new(-0.9 * aim.cos(), -0.9 * aim.sin(), -0.06)));
        // The eyes' offset is taken off the way to the partner on the flat.
        let (from, _) = dialogue_shot(
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Some(Vec3::new(0.0, 2.0, 1.7)),
            Some(Vec3::new(1.0, 6.0, 0.0)),
        );
        let (s, c) = turned.sin_cos();
        assert!(close(from, Vec3::new(1.0 - 0.9 * s, 3.0 + 0.9 * c, 1.7)));
        // A placeable's: 90% of the way, unnormalised, from 1 m up (the caller gives it no eyes: the (0, 0, 1) default).
        let (from, _) = dialogue_shot(
            Vec3::ZERO,
            Vec3::new(0.0, 1.0, 0.0),
            None,
            Some(Vec3::new(10.0, 0.0, 0.0)),
        );
        assert!(close(from, Vec3::new(9.0 * turned.cos(), 9.0 * turned.sin(), 1.0)));
    }

    /// 0x0068D6AE, 0x0068D7B5 to 0x0068D7F5: the rig's look target is the speaker plus the eyes' offset, its xy nudged by
    /// `s_nudgeScale` of the swung way and the nudge's sine of it turned a quarter clockwise, each sum on the x87 stack
    /// rounded to a float once, its z the eyes' less the double 0.06. The rig aims at the speaker plus that, from the camera.
    #[test]
    fn the_look_target_is_the_eyes_nudged_by_the_swung_offset() {
        let eyes = Vec3::new(0.0, 0.0, 1.7);
        let (from, look) = dialogue_shot(Vec3::ZERO, Vec3::Y, Some(eyes), Some(Vec3::new(5.0, 0.0, 0.0)));
        // The eyes' offset is (0, 0, 1.7) (facing +y turns nothing), so the camera's xy is the swung way itself.
        let (sx, sy) = (f64::from(from.x), f64::from(from.y));
        let nudge = f64::from(SHOT_NUDGE_SCALE);
        let target = Vec3::new(
            (nudge * sx + sy * SHOT_NUDGE_SIN) as f32,
            (sy * nudge - sx * SHOT_NUDGE_SIN) as f32,
            (f64::from(eyes.z) - SHOT_DROP) as f32,
        );
        assert_eq!(look, target - from);
        assert!(target.x.hypot(target.y) < 0.04, "a nudge of centimetres: {target:?}");
    }

    /// 0x0068D4B0 with no partner: 0.9 m along the speaker's facing, no eyes' offset, swung the same.
    #[test]
    fn with_no_partner_the_camera_is_09_m_along_the_speakers_facing() {
        let (from, look) = dialogue_shot(
            Vec3::new(2.0, 3.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Some(Vec3::new(0.0, 0.0, 1.7)),
            None,
        );
        let turned = 15f32.to_radians();
        assert!(close(
            from,
            Vec3::new(2.0 - 0.9 * turned.sin(), 3.0 + 0.9 * turned.cos(), 0.0)
        ));
        // It looks back along the swung line, 6 cm low.
        let aim = 17f32.to_radians();
        assert!(close(look, Vec3::new(0.9 * aim.sin(), -0.9 * aim.cos(), -0.06)));
        // On the spot (a partner standing on its eyes' foot), a creature is looked at from straight ahead, not from NaN.
        let (from, _) = dialogue_shot(Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), Some(Vec3::ZERO), Some(Vec3::ZERO));
        assert!(from.to_array().iter().all(|v| v.is_finite()));
    }

    /// 0x0068D523 to 0x0068D53F: with no partner each lane of the facing, z too, is its float times the double 0.9 rounded to
    /// a float, and the offset stays the zeros written at 0x0068D50B (the `JZ` at 0x0068D543 jumps past `EyesLocal`): the
    /// camera is the feet plus that, swung.
    #[test]
    fn with_no_partner_each_lane_of_the_facing_is_scaled_by_the_double_and_the_offset_is_zero() {
        let facing = Vec3::new(0.0, 0.6, 0.8);
        let at = Vec3::new(2.0, 3.0, 1.0);
        let (with_eyes, _) = dialogue_shot(at, facing, Some(Vec3::new(0.3, 0.2, 1.7)), None);
        let (without, _) = dialogue_shot(at, facing, None, None);
        assert_eq!(with_eyes, without);
        let vy = f64::from((f64::from(0.6_f32) * SHOT_SCALE) as f32);
        let swung = Vec3::new(
            (-vy * SHOT_SWING_SIN) as f32,
            (vy * SHOT_SWING_COS) as f32,
            (f64::from(0.8_f32) * SHOT_SCALE) as f32,
        );
        assert_eq!(with_eyes, at + swung);
    }

    /// 0x0068D54E to 0x0068D5A0: with a partner a creature's eyes are turned by `FromYawPitchRoll` of the facing's bearing and
    /// elevation, no roll, normalised: a facing pitched 30 degrees up tips eyes 1.7 m up back to about 1.7 cos 30.
    #[test]
    fn a_creature_speakers_eyes_are_turned_by_its_facings_bearing_and_elevation() {
        let facing = Vec3::new(0.0, 30f32.to_radians().cos(), 30f32.to_radians().sin());
        let eyes = Vec3::new(0.0, 0.0, 1.7);
        let (from, _) = dialogue_shot(Vec3::ZERO, facing, Some(eyes), Some(Vec3::new(0.0, 10.0, 0.0)));
        let turn = crate::math::Quat::from_yaw_pitch_roll(facing.to_angle(), facing.elevation(), 0.0).normalize();
        assert_eq!(from.z, turn.rotate(eyes).z);
        assert!((from.z - 1.7 * 30f32.to_radians().cos()).abs() < 1e-3, "{from:?}");
        // The bearing alone: facing +x (-90 degrees) carries an eye 0.1 m forward in the model to +x.
        let (from, _) = dialogue_shot(
            Vec3::ZERO,
            Vec3::X,
            Some(Vec3::new(0.0, 0.1, 1.7)),
            Some(Vec3::new(0.1, 10.0, 0.0)),
        );
        // The way from the eyes is straight up +y, swung: x is 0.1 less 0.9 sin 15.
        assert!(
            (from.x - (0.1 - 0.9 * 15f32.to_radians().sin())).abs() < 1e-5,
            "{from:?}"
        );
    }

    /// 0x0068D641, 0x0068D64F: a creature's camera stands the float 0.9 from its eyes on the flat, the way made unit, however far
    /// the partner is.
    #[test]
    fn a_creature_speakers_camera_is_0_9_m_from_its_eyes_whatever_the_partners_distance() {
        let eyes = Vec3::new(0.0, 0.0, 1.7);
        for partner in [Vec3::new(1.2, 1.6, 0.0), Vec3::new(30.0, 40.0, 0.0)] {
            let (from, _) = dialogue_shot(Vec3::ZERO, Vec3::Y, Some(eyes), Some(partner));
            assert!((from.x.hypot(from.y) - 0.9).abs() < 1e-6, "{from:?}");
            let way = partner.normalized() * SHOT_DISTANCE;
            let (vx, vy) = (f64::from(way.x), f64::from(way.y));
            let swung = Vec3::new(
                (vx * SHOT_SWING_COS - vy * SHOT_SWING_SIN) as f32,
                (vx * SHOT_SWING_SIN + vy * SHOT_SWING_COS) as f32,
                0.0,
            );
            assert_eq!(from, eyes + swung, "{partner:?}");
        }
    }

    /// 0x0068D5AF, 0x0068D65E to 0x0068D67E: a speaker that is no creature is shot from (0, 0, 1) up, the double 0.9 of the
    /// flat way to the partner out, not normalised.
    #[test]
    fn a_placeable_speaker_is_shot_from_1_m_up_0_9_of_the_way_out() {
        let at = Vec3::new(4.0, 5.0, 0.5);
        let (from, _) = dialogue_shot(at, Vec3::Y, None, Some(Vec3::new(14.0, 5.0, 3.0)));
        let vx = f64::from((10.0_f64 * SHOT_SCALE) as f32);
        let swung = Vec3::new((vx * SHOT_SWING_COS) as f32, (vx * SHOT_SWING_SIN) as f32, 0.0);
        assert_eq!(from, (at + Vec3::new(0.0, 0.0, 1.0)) + swung);
        assert!((from.x - at.x - 9.0 * 15f32.to_radians().cos()).abs() < 1e-4);
    }

    /// 0x0068D6BF to 0x0068D714: the way is swung counterclockwise, its z kept, each lane one x87 sum rounded to a float; the
    /// camera is the feet plus the eyes' offset, that sum then plus the swung way (two `ADDPS`).
    #[test]
    fn the_camera_is_the_feet_plus_the_offset_plus_the_swung_way() {
        let at = Vec3::new(271.3933, 300.8003, 1.1725);
        let partner = Vec3::new(270.0582, 300.2379, 1.2033);
        let (from, _) = dialogue_shot(at, Vec3::Y, None, Some(partner));
        let off = Vec3::new(0.0, 0.0, 1.0);
        let scale = |a: f32| f64::from((f64::from(a) * SHOT_SCALE) as f32);
        let (vx, vy) = (scale(partner.x - at.x - off.x), scale(partner.y - at.y - off.y));
        let swung = Vec3::new(
            (vx * SHOT_SWING_COS - vy * SHOT_SWING_SIN) as f32,
            (vx * SHOT_SWING_SIN + vy * SHOT_SWING_COS) as f32,
            0.0,
        );
        assert_eq!(from, (at + off) + swung);
    }

    /// 0x0068D726, 0x0068D802: the camera is set at once (`SetPosition`, 0 seconds) and the rig told to look at the speaker
    /// plus the offset (`StartLookAt`); the rig's look-at (`UpdateLookAt` 0x006C3010) then aims from the camera at the
    /// speaker's place plus that offset, which is the look answered.
    #[test]
    fn the_rig_placed_and_told_to_look_aims_along_the_look_answered() {
        let at = Vec3::new(12.0, -7.0, 2.0);
        let (from, look) = dialogue_shot(
            at,
            Vec3::new(0.6, 0.8, 0.0),
            Some(Vec3::new(0.0, 0.1, 1.7)),
            Some(Vec3::new(15.0, -9.0, 2.5)),
        );
        let offset = (look + from) - at;
        let mut rig = crate::camera::camera_rig::Rig::default();
        rig.set_position([from.x, from.y, from.z, 0.0], 0.0, 0);
        rig.start_look_at(7, [offset.x, offset.y, offset.z, 0.0], None);
        rig.update(0.016, &|id| (id == 7).then_some([at.x, at.y, at.z, 0.0]));
        let aim = rig.orientation.rotate(Vec3::Y);
        let unit = look.normalized();
        let d = aim - unit;
        assert!(
            d.x.abs() < 1e-4 && d.y.abs() < 1e-4 && d.z.abs() < 1e-4,
            "{aim:?} {unit:?}"
        );
        // The look is down at the eyes' height less the drop, from a camera level with the eyes.
        assert!((look.z + SHOT_DROP as f32).abs() < 1e-5, "{look:?}");
    }

    /// 0x0068D750: the field of view is the double 40 over the renderer's aspect, rounded to a float.
    #[test]
    fn the_field_of_view_is_40_degrees_over_the_aspect() {
        assert_eq!(dialogue_fov(2.0), 20.0);
        let aspect = 16.0_f32 / 9.0;
        assert_eq!(dialogue_fov(aspect), (f64::from(SHOT_FOV) / f64::from(aspect)) as f32);
    }

    /// `GetCameraPartner` 0x0068D28D: a controlled creature that is not the owner is the partner, not the hero.
    #[test]
    fn the_partner_is_the_controlled_creature_when_it_does_not_own_the_conversation() {
        assert_eq!(partner_is(5, 9, 1, crate::scripting::value::OBJECT_INVALID), 5);
    }

    /// `GetCameraPartner` 0x0068D287, 0x0068D293: the controlled creature owning the conversation gives way to the hero.
    #[test]
    fn the_partner_is_the_hero_when_the_controlled_creature_owns_the_conversation() {
        assert_eq!(partner_is(9, 9, 1, crate::scripting::value::OBJECT_INVALID), 1);
    }

    /// `GetCameraPartner` 0x0068D27D: no controlled creature, the hero, with an owner or with none.
    #[test]
    fn the_partner_is_the_hero_with_no_controlled_creature() {
        let invalid = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(partner_is(invalid, 9, 1, invalid), 1);
        assert_eq!(partner_is(invalid, invalid, 1, invalid), 1);
    }

    /// `GetCameraPartner` 0x0068D287: only the controlled id is matched against the owner; the hero owning the conversation
    /// does not stop another controlled creature being the partner.
    #[test]
    fn a_controlled_creature_is_the_partner_when_the_hero_owns_the_conversation() {
        assert_eq!(partner_is(5, 1, 1, crate::scripting::value::OBJECT_INVALID), 5);
    }

    /// `GetHeroCreature` 0x0068CFA0: with no hero creature made yet (the party's hero id invalid), the hero fallback is no
    /// creature (`GetCreatureById` 0x005D58C0 null), whether none is controlled or the controlled one owns the conversation.
    #[test]
    fn with_no_hero_the_hero_fallback_is_no_creature() {
        let invalid = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(partner_is(invalid, 9, invalid, invalid), invalid);
        assert_eq!(partner_is(9, 9, invalid, invalid), invalid);
    }

    /// 0x0068DDD0 and 0x0068DC10: a lone empty reply is taken by itself; Skip takes a first reply that is empty.
    #[test]
    fn a_lone_empty_reply_is_the_one_taken_by_itself() {
        assert!(lone_reply(1, true));
        assert!(!lone_reply(1, false));
        assert!(!lone_reply(2, true));
        assert!(!lone_reply(0, true));
        assert!(skip_takes_reply(1, true));
        assert!(skip_takes_reply(3, true));
        assert!(!skip_takes_reply(0, true));
        assert!(!skip_takes_reply(2, false));
    }

    /// 0x0068DDD0 and 0x0068DC3A: Skip is ignored for a second after the update takes a lone continue.
    #[test]
    fn skip_is_ignored_for_a_second_after_a_lone_continue() {
        let mut lockout = Lockout::default();
        assert!(!lockout.locked());
        lockout.start();
        assert!(lockout.locked());
        lockout.tick(0.6);
        assert!(lockout.locked());
        lockout.tick(0.6);
        assert!(!lockout.locked());
    }

    /// `GameModeDialog::Update` 0x0068DE2E: the lockout (+0x258) loses each frame's seconds exactly, `FSUB` of the frame.
    #[test]
    fn the_lockout_runs_down_by_each_frames_seconds() {
        let mut lockout = Lockout::default();
        lockout.start();
        assert_eq!(lockout.left(), SKIP_LOCKOUT);
        lockout.tick(0.25);
        assert_eq!(lockout.left(), SKIP_LOCKOUT - 0.25);
        lockout.tick(0.75);
        assert_eq!(lockout.left(), 0.0);
        assert!(!lockout.locked(), "0 left is not locked");
        lockout.tick(0.5);
        assert_eq!(lockout.left(), -0.5, "it keeps running down below 0");
    }

    /// `GameModeDialog::Update` 0x0068E05A-0x0068E065: a no-cut line's lone empty reply, its speaker's voice finished, is
    /// queued as reply 0 (`QueueReply(0)`) and the lockout set to 1.0; the lone test takes no account of +0x1B4.
    #[test]
    fn a_finished_voice_queues_a_lone_continue_and_starts_the_lockout() {
        let lone = lone_reply(1, true);
        assert_eq!(voice_end(lone, true, true), VoiceEnd::TakeContinue);
        let mut playing = crate::conversation::playing::Playing::new(9, "", "c", 0, Default::default(), false);
        playing.replies = vec![crate::conversation::NO_REPLY];
        playing.timer.offer();
        // What the update does of `TakeContinue`: the slot the next update takes, and the lockout.
        playing.queued.get_or_insert(0);
        playing.lockout.start();
        assert_eq!(playing.queued, Some(0));
        assert_eq!(playing.lockout.left(), SKIP_LOCKOUT);
        assert!(!playing.accepts_reply(false), "a reply chosen meanwhile is refused");
    }

    /// `GameModeDialog::Update` 0x0068DE07-0x0068DE18 and `QueueReply` 0x0068D020: a reply chosen is written to the slot
    /// (+0x254), which the next update takes and clears to -1, so it is taken once.
    #[test]
    fn a_queued_reply_is_taken_once_by_the_next_update() {
        let mut playing = crate::conversation::playing::Playing::new(9, "", "c", 0, Default::default(), false);
        playing.replies = vec![3, 4];
        playing.timer.offer();
        assert!(playing.select_reply(false, &[Some(true), Some(true)], 1));
        assert_eq!(playing.queued.take(), Some(1));
        assert_eq!(playing.queued.take(), None, "the slot is cleared once taken");
    }

    /// `GameModeDialog::ShowLine` 0x0068E250, the no-cut branch (0x0068E8C2-0x0068E961): the line's length is its speaker's voice
    /// length, or [`NO_VOICE_SECONDS`] (0x00C01814) for a NoVOIngame line whatever voice there is; the tail takes
    /// [`LINE_LEAD`] off it.
    #[test]
    fn game_mode_dialog_show_line_0x0068e250_times_a_no_cut_line_by_its_voice() {
        assert_eq!(line_length(4.3, false), 4.3);
        assert_eq!(line_length(4.3, true), NO_VOICE_SECONDS);
        assert_eq!(line_length(0.0, true), NO_VOICE_SECONDS);
        let mut timer = LineTimer::default();
        timer.show(Some(line_length(4.3, false)));
        assert!((timer.seconds() - (4.3 - LINE_LEAD)).abs() < 1e-6);
        timer.show(Some(line_length(4.3, true)));
        assert!((timer.seconds() - (NO_VOICE_SECONDS - LINE_LEAD)).abs() < 1e-6);
    }

    /// `GameModeDialog::ShowLine` 0x0068E250, the common tail (0x0068EBFC-0x0068EC3D): [`LINE_LEAD`] (0x00C01810) comes off the
    /// length, and a result of 0 or less is written as 0 (`FCOM` against 0, 0x0068EC18), so a line shown is never on offer
    /// already.
    #[test]
    fn game_mode_dialog_show_line_0x0068e250_takes_the_lead_off_and_stops_at_zero() {
        let mut timer = LineTimer::default();
        timer.show(Some(2.0));
        assert!((timer.seconds() - (2.0 - LINE_LEAD)).abs() < 1e-6);
        for short in [LINE_LEAD, 0.1, 0.0] {
            timer.show(Some(short));
            assert_eq!(timer.seconds(), 0.0);
            assert!(!timer.offered());
        }
    }

    /// 0x0068E250: event 86 once per no-cut line with a creature speaker.
    #[test]
    fn event_86_is_sent_for_a_no_cut_line_with_a_creature_speaker() {
        assert!(sends_enters_dialogue(false, true));
        assert!(!sends_enters_dialogue(true, true));
        assert!(!sends_enters_dialogue(false, false));
    }

    /// 0x006913E0: the controlled creature idles; the owner's commands are cleared, the pause played, the controller stopped, and
    /// the owner turned to the partner (not the partner to the owner).
    #[test]
    fn the_owner_stops_and_turns_to_the_partner_at_the_start() {
        let steps = entry_steps(true, Some(Vec3::new(0.0, 0.0, 0.0)), Some(Vec3::new(0.0, -2.0, 0.0)));
        assert_eq!(
            steps,
            [
                EntryStep::StopControlled,
                EntryStep::ClearCommands,
                EntryStep::PlayPause,
                EntryStep::HardStop,
                EntryStep::Face(Vec3::new(0.0, -1.0, 0.0)),
            ]
        );
        // No partner or no owner: only the controlled creature stops. On the partner's spot: faced +x, `Normalized`'s fallback (0x00451A30).
        assert_eq!(entry_steps(true, Some(Vec3::ZERO), None), [EntryStep::StopControlled]);
        assert!(entry_steps(false, None, Some(Vec3::ZERO)).is_empty());
        assert_eq!(
            entry_steps(false, Some(Vec3::new(1.0, 1.0, 1.0)), Some(Vec3::new(1.0, 1.0, 1.0))),
            [
                EntryStep::ClearCommands,
                EntryStep::PlayPause,
                EntryStep::HardStop,
                EntryStep::Face(Vec3::new(1.0, 0.0, 0.0))
            ]
        );
    }

    /// `BeginConversation` 0x006913E0, 0x0069157B-0x0069158C: a controlled creature has its controller set to state 0 whatever
    /// else is there; with none (0x00691582 `jz`), nothing is done for it, and the owner's steps still follow.
    #[test]
    fn begin_conversation_0x006913e0_stops_the_controlled_creature_only_when_there_is_one() {
        assert_eq!(entry_steps(true, None, None), [EntryStep::StopControlled]);
        assert!(entry_steps(false, None, None).is_empty());
        let steps = entry_steps(false, Some(Vec3::ZERO), Some(Vec3::new(3.0, 0.0, 0.0)));
        assert!(!steps.contains(&EntryStep::StopControlled));
        assert_eq!(steps.len(), 4, "the owner's four steps, without the controlled one's");
    }

    /// `BeginConversation` 0x006913E0, 0x0069157B against 0x00691779: the controlled creature is stopped first, before the
    /// owner's clear, pause, stop and turn, in that order.
    #[test]
    fn begin_conversation_0x006913e0_does_the_steps_in_the_exes_order() {
        let steps = entry_steps(true, Some(Vec3::ZERO), Some(Vec3::new(0.0, 4.0, 0.0)));
        assert_eq!(
            steps,
            [
                EntryStep::StopControlled,
                EntryStep::ClearCommands,
                EntryStep::PlayPause,
                EntryStep::HardStop,
                EntryStep::Face(Vec3::new(0.0, 1.0, 0.0)),
            ]
        );
    }

    /// `BeginConversation` 0x006913E0, 0x00691755 (no partner) and 0x00691771 (no owner) jump past the owner's steps: neither
    /// missing one gets any clear, pause, stop or turn, and the partner is never given one of its own.
    #[test]
    fn begin_conversation_0x006913e0_turns_no_one_without_both_owner_and_partner() {
        let owners_steps = |s: &[EntryStep]| s.iter().any(|s| *s != EntryStep::StopControlled);
        assert!(!owners_steps(&entry_steps(true, Some(Vec3::ZERO), None)));
        assert!(!owners_steps(&entry_steps(true, None, Some(Vec3::ZERO))));
        let both = entry_steps(false, Some(Vec3::ZERO), Some(Vec3::new(-2.0, 0.0, 0.0)));
        let faces: Vec<_> = both.iter().filter(|s| matches!(s, EntryStep::Face(_))).collect();
        assert_eq!(
            faces,
            [&EntryStep::Face(Vec3::new(-1.0, 0.0, 0.0))],
            "one turn, the owner's, toward the partner"
        );
    }

    /// `BeginConversation` 0x006913E0, 0x00691732-0x00691736 (`fldz; fstp [+0x258]`): a conversation starts with the post-skip
    /// lockout at 0, so its first reply is taken at once.
    #[test]
    fn begin_conversation_0x006913e0_starts_with_no_skip_lockout() {
        let playing = crate::conversation::playing::Playing::new(9, "", "c", 0, Default::default(), false);
        assert_eq!(playing.lockout.left(), 0.0);
        assert!(!playing.lockout.locked());
    }

    /// 0x0067CEB6: the entry nearest the leader in xy, the height ignored.
    #[test]
    fn the_stage_is_the_entry_nearest_the_leader_on_the_flat() {
        let entries = [
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(3.0, 4.0, 50.0),
            Vec3::new(0.0, 6.0, 0.0),
        ];
        // Entry 1 is 5 m away on the flat (50 m up, which does not count); entry 2 is 6.
        assert_eq!(nearest_entry_xy(&entries, Vec3::ZERO), Some(1));
        assert_eq!(nearest_entry_xy(&[], Vec3::ZERO), None);
    }

    /// 0x00A63B20 and 0x007F2460: in the running game (Redcliffe, Ladder/Slot_11) Alistair's 43 degree turn was left at 3.4 degrees
    /// done when his line's cut bound him (one creature update of 6.3 ms: 3.40), and Murdock's 19.7 degrees was done (an update
    /// of 41 ms or more); a bind ends the turn, a line with no cut lets it finish.
    #[test]
    fn the_owners_turn_is_cut_short_by_a_binding_cut() {
        let done = |angle: f32, updates: &[f32]| angle - turn_left_at_bind(angle, updates);
        assert!((done(43.0, &[0.0063]) - 3.4).abs() < 0.05);
        assert!(turn_left_at_bind(19.66, &[0.045]).abs() < 1e-4);
        // Sign kept, never past the angle.
        assert!((turn_step(-43.0, 0.0063) + 3.4).abs() < 0.05);
        assert_eq!(turn_step(-1.0, 1.0), -1.0);
        // No update between the entry and the bind, no turn.
        assert_eq!(turn_left_at_bind(43.0, &[]), 43.0);
        // Many short updates finish it (a line with no cut binds no one).
        assert!(turn_left_at_bind(43.0, &[0.016; 20]).abs() < 1e-4);
    }

    /// The rig's pose in the running game for a no-cut line (Murdock speaking, the hero 1.45 m off, Redcliffe, 16:9): Murdock's
    /// feet (271.3933, 300.8003, 1.1725) facing 67.158 degrees, his eyes 0.091 m forward and 1.7381 m up, the hero at
    /// (270.0582, 300.2379); the rig at (270.5984, 300.2127, 2.9106) looking along (0.7661, 0.6393, -0.0665), a field of view
    /// of 22.5. Read from the rig (`CClientExoApp::GetCamera` 0x005D5000, +0x70, +0x90, +0xA0) through Eluvian.
    #[test]
    fn a_line_is_shot_as_the_running_game_shot_it() {
        let facing = Vec3::new(-(67.158_f32.to_radians().sin()), -(67.158_f32.to_radians().cos()), 0.0);
        // In the model (facing +y); `PlaceDialogueCamera` turns them by the facing.
        let eyes = Vec3::new(0.0, 0.091, 1.7381);
        let (from, look) = dialogue_shot(
            Vec3::new(271.3933, 300.8003, 1.1725),
            facing,
            Some(eyes),
            Some(Vec3::new(270.0582, 300.2379, 1.2033)),
        );
        let off = from - Vec3::new(270.5984, 300.2127, 2.9106);
        assert!(
            off.x.abs() < 2e-3 && off.y.abs() < 2e-3 && off.z.abs() < 2e-3,
            "{from:?}"
        );
        let length = (look.x * look.x + look.y * look.y + look.z * look.z).sqrt();
        let aim = [look.x / length, look.y / length, look.z / length];
        assert!(
            (0..3).all(|i| (aim[i] - [0.7661, 0.6393, -0.0665][i]).abs() < 1e-3),
            "{aim:?}"
        );
        assert!((SHOT_FOV / (16.0 / 9.0) - 22.5).abs() < 1e-4);
    }

    /// A voice's length is the face's while its face plays, else the sound's, else none; it is finished when neither plays.
    #[test]
    fn a_voice_is_the_faces_length_and_ends_with_the_face_and_the_sound() {
        assert_eq!(voice_length(Some(3.2), Some(2.9)), 3.2);
        assert_eq!(voice_length(None, Some(2.9)), 2.9);
        assert_eq!(voice_length(None, None), 0.0);
        assert!(voice_finished(false, false));
        assert!(!voice_finished(true, false), "the sound still plays");
        assert!(!voice_finished(false, true), "the face still plays");
    }

    /// The update takes a lone continue of a voiced speaker once the voice ends, tells the movie for other replies, and does
    /// nothing for a speaker with no voice.
    #[test]
    fn a_voice_that_ends_takes_the_lone_continue_or_tells_the_movie() {
        assert_eq!(voice_end(true, true, true), VoiceEnd::TakeContinue);
        assert_eq!(voice_end(false, true, true), VoiceEnd::TellMovie);
        assert_eq!(voice_end(true, true, false), VoiceEnd::Nothing);
        assert_eq!(
            voice_end(true, false, true),
            VoiceEnd::Nothing,
            "no voice, no auto-continue"
        );
        assert_eq!(voice_end(false, false, true), VoiceEnd::Nothing);
    }

    /// The skip's flag: set by a Skip, kept by one that sought a marker or took a reply, cleared by one that did neither and by
    /// a new conversation.
    #[test]
    fn the_cancel_fade_flag_lives_from_a_skip_to_a_skip_that_takes_nothing() {
        let mut flag = CancelFade::default();
        assert!(!flag.resets_face());
        flag.skip();
        assert!(flag.resets_face(), "the next stop resets the face");
        assert!(flag.resets_face(), "and the one after, until cleared");
        flag.skip_took_nothing();
        assert!(!flag.resets_face());
        flag.skip();
        flag.enter();
        assert!(!flag.resets_face(), "a new conversation clears it");
    }

    /// `GameModeDialog::Enter` (0x0068FE40) zeroes +0x2C9 (0x0068FE70): a flag the last conversation's Skip left set (one that
    /// took the empty continue never clears it, 0x0068DDA3 not reached) does not reach the new conversation's first stop.
    #[test]
    fn game_mode_dialog_enter_clears_the_cancel_fade_flag_a_skip_left_set() {
        let mut flag = CancelFade::default();
        flag.skip();
        assert!(flag.resets_face(), "left set as the conversation ends");
        flag.enter();
        assert!(!flag.resets_face());
        flag.enter();
        assert!(!flag.resets_face(), "an enter with the flag clear leaves it clear");
    }
}
