//! How a conversation is staged and filmed: the dialogue mode's rules (`GameModeDialog`, the exe's 0x0068D270 to
//! 0x006913E0), as numbers and choices with no engine in them. The app (crates/paragon/src/conversation/) keeps the
//! camera's transform, the bones, the movement controllers and the systems; each rule here names the function that
//! decides it.
//!
//! Read 2026-11-05 (the conversation-staging spec, checked by a second reader): the exe films a line two ways and no
//! other, the fixed close-up of its speaker for a line with no cut ([`dialogue_shot`], recomputed every frame) and the
//! line's cut's own camera; and the only body turn of a conversation is the owner's, at its start ([`entry_steps`]).
//!
//! The close-up's figures are `PlaceDialogueCamera`'s (0x0068D4B0) constants, read: a swing's cosine and sine (15
//! degrees'), the 0.9 m, a field of view of 40 degrees over the aspect, 0.06 m, and the look target's nudge
//! (`s_nudgeScale`, 1 - cos 2 degrees, and sin 2 degrees) ([`SHOT_SWING_COS`], [`SHOT_SWING_SIN`], [`SHOT_DISTANCE`],
//! [`SHOT_FOV`], [`SHOT_DROP`], [`SHOT_NUDGE_SCALE`], [`SHOT_NUDGE_SIN`]). The exe holds no angle for either turn, only
//! these. Checked against the running game (2026-11-05, Redcliffe, Ladder/Slot_11, a no-cut line of Murdock's through
//! `BeginConversation`, 1280x720): the camera within 0.4 mm of the rig's pose, its direction to four places, its field
//! of view 22.5 exactly (the test `a_line_is_shot_as_the_running_game_shot_it`). The pause at the start is the owner's
//! slot 0xB0 called as (1, 1.0, -1.0, 1) (`BeginConversation` 0x006913E0: 0x0069177E `fld [0x00ae2e00]`, 0x00691797
//! `fld1`, 0x0069179C `push 1`, 0x00691786 `mov edx, [eax+0xb0]`, 0x0069179E `call edx`), [`EntryStep::PlayPause`].

use crate::game::combat::perception::distance_2d;
use crate::math::Vec3;
/// A line's timer is its voice's (or cut's) length less this (`s_replyLeadSeconds`, 0x00C01810), none below 0
/// (`ShowLine` 0x0068E250's common tail).
pub const LINE_LEAD: f32 = 0.3;
/// A NoVOIngame line's length (`s_noVoiceLineSeconds`, 0x00C01814).
pub const NO_VOICE_SECONDS: f32 = 1.0;
/// The seconds `Skip` is ignored after a lone empty reply was taken by the mode's update (`+0x258 = 1.0`, 0x0068DF4A
/// and 0x0068DEA4 of `GameModeDialog::Update` 0x0068DDD0).
pub const SKIP_LOCKOUT: f32 = 1.0;

/// The close-up's distance from a creature speaker's eyes, metres (`PlaceDialogueCamera` 0x0068D4B0: the float at
/// 0x00AF91D0 handed to `Vector3::Scale3` 0x008D8B00, 0x0068D62E).
pub const SHOT_DISTANCE: f32 = 0.9;
/// The share of the speaker's facing (no partner) or of a placeable's way to the partner the close-up stands at (the
/// double at 0x00B0E1F8, which holds the float 0.9 widened, `FLD` at 0x0068D525 and 0x0068D662): each float times it on
/// the x87 stack, rounded to a float.
pub const SHOT_SCALE: f64 = 0.9_f32 as f64;
/// The close-up is swung about z from the line to the partner by a turn of this cosine (0x0068D4B0: the double at
/// 0x00B0E1E8, a float widened, `FLD` at 0x0068D6CA; 15 degrees').
pub const SHOT_SWING_COS: f64 = 0.965_925_8_f32 as f64;
/// The swing's sine (the double at 0x00B0E1E0, a float widened, `FLD` at 0x0068D6D8).
pub const SHOT_SWING_SIN: f64 = 0.258_819_04_f32 as f64;
/// The look target is nudged from the eyes by this much of the swung offset (`s_nudgeScale` 0x00C34DB0, set once from
/// the float at 0x00B0E1D8, 0x0068D7A3; 1 - cos 2 degrees) and by [`SHOT_NUDGE_SIN`] of it turned a quarter: the way
/// back from the camera turned 2 degrees.
pub const SHOT_NUDGE_SCALE: f32 = 0.000_609_159_47;
/// The nudge's sine (the double at 0x00B0E1D0, a float widened, `FLD` at 0x0068D7D5; sin 2 degrees).
pub const SHOT_NUDGE_SIN: f64 = 0.034_899_496_f32 as f64;
/// The camera looks this far below the eyes, metres (0x0068D4B0: the double at 0x00B0E1F0, the float 0.06 widened,
/// taken off the look target's z, `FSUB` at 0x0068D6AE).
pub const SHOT_DROP: f64 = 0.06_f32 as f64;
/// The close-up's vertical field of view over the aspect, degrees (0x0068D4B0: the double 40 at 0x00AF70C8 over the
/// renderer's aspect, `FDIVR` at 0x0068D750; 22.5 at 16:9).
pub const SHOT_FOV: f32 = 40.0;

/// A line with no cut whose speaker exists: 1.0 for a NoVOIngame line (0x0068E944), else the speaker's voice length as
/// `GetVoiceLength` answers it just after the voice was played (0x0068E959; [`voice_length`], 0 where no voice plays):
/// what `ShowLine` 0x0068E250 writes to the line's timer before its common tail takes the lead off
/// ([`LineTimer::show`]).
pub fn line_length(voice: f32, no_vo: bool) -> f32 {
    if no_vo { NO_VOICE_SECONDS } else { voice }
}

/// A line cut's length for its timer: the cut's run time (the player's +0x8, 0x0068E5F4), or 1.0 where the cut plays
/// until its voice completes (+0x11C, 0x0068E5CB) and the line is NoVOIngame (0x0068E5DB): what `ShowLine` 0x0068E250
/// writes to the line's timer before its common tail takes the lead off ([`LineTimer::show`]).
pub fn cut_line_length(run_time: f32, play_until_vo: bool, no_vo: bool) -> f32 {
    if play_until_vo && no_vo {
        NO_VOICE_SECONDS
    } else {
        run_time
    }
}

/// The line's timer, `GameModeDialog` +0x2C4: the seconds until the line's replies are offered, below 0 once they are
/// (the offer writes -1.0, 0x00AE2E00). Zero from the constructor (0x00691011) and `ResetConversationState`
/// (0x0068F420).
///
/// - `ShowLine` (0x0068E250) writes the line's length (`line_timer`'s or [`cut_line_length`]'s) and its common tail
///   takes [`LINE_LEAD`] off, none below 0 (0x0068EC1F). A slideshow's line (the conversation forced, +0x20D,
///   0x0068E485) and a line whose speaker object does not exist (0x0068E728) write no length: the tail takes the lead
///   off what the timer held.
/// - `GameModeDialog::Update` (0x0068DDD0) offers at once when the line's cut has finished and the timer is not below 0
///   (0x0068DE8E), and at its tail counts a timer that is not below 0 down by the frame (0x0068E1DD), offering once it
///   is 0 or less (0x0068E1FD).
/// - `Skip` (0x0068DC10) offers at once a timer that is not below 0.
///
/// So the replies are offered exactly while the timer is below 0, and each offer happens once per line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineTimer(f32);

/// What the offer writes to the timer (`fld [0x00AE2E00]`, -1.0, at 0x0068E215 and 0x0068DEA8).
const OFFERED: f32 = -1.0;

impl LineTimer {
    /// `ShowLine`: the line's length, or `None` to keep what the timer held (a slideshow's line, a missing speaker),
    /// less the lead, none below 0 (0x0068EBFC-0x0068EC3D).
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

    /// The update's tail (0x0068E1C7): a timer not below 0 runs down by the frame's seconds, and offers once it is 0 or
    /// less (0x0068E1FD); true where this one offers.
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

/// The close-up of a line with no cut: where the camera stands and the direction it looks, from the speaker's feet
/// `at`, in the game's space (z up) (`GameModeDialog::PlaceDialogueCamera` 0x0068D4B0). `facing` is the speaker's
/// facing vector (object +0x130); `eyes` a creature speaker's eyes in its model (`CCCreature::EyesLocal` 0x006A1BF0,
/// [`eyes_local`]), `None` for anything else; `partner` the camera partner's feet ([`partner_is`]), `None` for no
/// partner.
///
/// - With a partner, the offset from the feet is a creature's eyes turned by its facing (`Quaternion::FromYawPitchRoll`
///   of the facing's `ToAngle` and `Elevation`, no roll, normalised, 0x0068D54E-0x0068D576; `RotateVector` 0x0068D5A0),
///   anything else's `(0, 0, 1)`. The way to the partner's feet is taken on the flat, the offset's xy off it (`SUBPS`
///   at 0x0068D619 and 0x0068D621): a creature stands [`SHOT_DISTANCE`] along it made unit (`Vector3::Normalized`
///   0x00451A30, one too short the unit x), anything else [`SHOT_SCALE`] of the way.
/// - With none, the offset is zero, eyes or not, and the camera [`SHOT_SCALE`] of the facing out
///   (0x0068D523-0x0068D53F).
///
/// That is swung about z by [`SHOT_SWING_COS`] and [`SHOT_SWING_SIN`], its z kept (0x0068D6BF-0x0068D6F0), and the
/// camera stands at the feet plus the offset, plus the swung way (`ADDPS` at 0x0068D6C3 and 0x0068D714). The exe gives
/// the rig a look target, the speaker plus an offset (`CameraRig::StartLookAt`, 0x0068D802): the offset's xy nudged by
/// [`SHOT_NUDGE_SCALE`] of the swung way and [`SHOT_NUDGE_SIN`] of it turned a quarter, its z [`SHOT_DROP`] low
/// (0x0068D6AE, 0x0068D7B5-0x0068D7F5). The look answered is the way the rig aims, the speaker plus that offset less
/// the camera (the rig's look-at, camera_rig.rs). The x87 sums are rounded to a float once each, as the exe stores
/// them.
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

/// The nodes `CCCreature::EyesLocal` (0x006A1BF0) looks up in the creature's model, by name in lower case, in the order
/// it asks: `eye_Left` and `eye_Right`, then `LeftEye` and `RightEye`, then `Head`.
pub const EYE_NODES: [&str; 5] = ["eye_left", "eye_right", "lefteye", "righteye", "head"];

/// The creature's eyes in model space (`CCCreature::EyesLocal` 0x006A1BF0): the midpoint of the bind places of
/// `eye_Left` and `eye_Right` (0x006A1DAB, each the translation of the node's bind matrix, `GetBindMatrices`
/// 0x0055DD70, times unit w), where either is missing the midpoint of `LeftEye` and `RightEye`, where either is missing
/// the place of `Head` (0x006A1E90), and where there is none (0, 0, 1.75). `bind` answers for a node by its name in
/// lower case.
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

/// The camera partner (`GetCameraPartner` 0x0068D270): the controlled creature, unless it owns the conversation, and
/// then the hero (`GetHeroCreature` 0x0068CFA0: the party's +0x1F8). `None` where there is no controlled creature to be
/// the partner (an invalid id): the hero is the partner then.
pub fn partner_is(controlled: u32, owner: u32, hero: u32, invalid: u32) -> u32 {
    if controlled != invalid && controlled != owner {
        controlled
    } else {
        hero
    }
}

/// A lone empty reply: the offered replies are one, and it is the "continue" (id -1, or a line with no text). The
/// mode's update takes it by itself when the line is over (0x0068DDD0), and the same test holds for the cut line's
/// (+0x1B4 aside).
pub fn lone_reply(offered: usize, first_empty: bool) -> bool {
    offered == 1 && first_empty
}

/// What `Skip` does with the replies (`HandleMessage_SkipDialogMessage` 0x0068DC10): there are replies and the first is
/// empty (the vector not empty; the test is on the first reply alone, 0x0068DD20): it is taken, TakeReply (0x0068D8F0)
/// at once, with no lockout.
pub fn skip_takes_reply(offered: usize, first_empty: bool) -> bool {
    offered > 0 && first_empty
}

/// The post-skip lockout (`+0x258`): set to [`SKIP_LOCKOUT`] by the update's own taking of a lone continue, run down by
/// the frame, and `Skip` returns at once while it is above 0 (0x0068DC3A), as a reply chosen does
/// (`HandleMessage_SelectResponseMessage` 0x0068D050 tests it before `QueueReply`, 0x0068D0A6).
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

/// A line's voice length (`AnimBase::GetVoiceLength` 0x00A5D4D0, which `ShowLine` 0x0068E250 reads into the line's
/// timer): the face animation's duration (`face_duration`) while the speaker's face player is playing one, else the
/// sound's length where its event is playing, else 0.
pub fn voice_length(face: Option<f32>, sound: Option<f32>) -> f32 {
    face.or(sound).unwrap_or(0.0)
}

/// Whether a voice has finished (`AnimBase::IsVoiceFinished` 0x00A5D440): its sound is not playing (or there is none)
/// and the speaker's face player is not playing an animation (or there is no face player).
pub fn voice_finished(sound_playing: bool, face_playing: bool) -> bool {
    !sound_playing && !face_playing
}

/// What `GameModeDialog::Update` does each frame of a line with no cut, from the offered replies, the speaker's voice
/// and the update's state (0x0068DDD0): a lone empty reply of a speaker that has a voice, once that has finished, is
/// queued (`QueueReply(0)`, taken at the next update) and the skip lockout started; with other replies a finished voice
/// has the movie told (`GUI::InvokeConversationOnNPCLineFinished` 0x0068CC60), on every such frame; a speaker with no
/// voice does neither.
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

/// The previous speaker's face reset at once when its voice is stopped, `GameModeDialog` +0x2C9 (`StopVoice`'s
/// `cancelFade`, 0x00A5D360, which `TakeReply` 0x0068D973 and `ShowLine` 0x0068E250 pass; `CancelFadeOut` 0x0084E790
/// writes -1.0 to the face player's fade). Its life: zero from the constructor (0x00690E70) and at each entry (`Enter`
/// 0x0068FE40, 0x0068FE70); set by a Skip that is not ignored (0x0068DC67); cleared again by that Skip's last path,
/// where it sought no skip marker and took no reply (0x0068DDA3); and so left set by a Skip that sought a marker or
/// took the empty continue, for every later stop until a Skip that does neither.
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

/// Whether a line's start sends EVENT_TYPE_CREATURE_ENTERS_DIALOGUE (86): a line with no cut whose speaker is a
/// creature that exists (`ShowLine` 0x0068E250's no-cut branch; the cut-bound path sends it at each bind instead). Once
/// per such line, to the module, from the speaker, delivered at once (`AIMaster::DeliverNow(speaker, module, 10,
/// event)`).
pub fn sends_enters_dialogue(line_has_cut: bool, speaker_is_creature: bool) -> bool {
    !line_has_cut && speaker_is_creature
}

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

/// What the dialogue mode's entry does to the people in it: the controlled creature stopped, and, with the owner and
/// the camera partner both existing, the owner's commands cleared, the pause played, the controller hard-stopped, and
/// the owner turned to the partner. The partner is not turned. The owner standing on the partner faces +x
/// (`Normalized`'s fallback).
pub fn entry_steps(controlled: bool, owner: Option<Vec3>, partner: Option<Vec3>) -> Vec<EntryStep> {
    let mut steps = Vec::new();
    if controlled {
        steps.push(EntryStep::StopControlled);
    }
    if let (Some(o), Some(p)) = (owner, partner) {
        steps.extend([EntryStep::ClearCommands, EntryStep::PlayPause, EntryStep::HardStop]);
        // `Vector3::Normalized` (0x00451A30, 0x00451A61 `test ah, 0x41; jp`) answers (1, 0, 0) for a squared length of
        // 1e-6 or less, and `SetDesiredFacing` turns the owner to what it is given (0x006917D6): standing on the
        // partner it faces +x.
        steps.push(EntryStep::Face((p - o).normalized()));
    }
    steps
}

/// How far one creature update turns a creature that has `angle` degrees to go
/// (`MovementController::TurnTowardMovement` 0x00A63B20, every update of a standing turn, state 4): at most `dt`
/// seconds' worth of 180 degrees per (0.4 - 0.28 |angle| / 180) seconds (doubles 0x00AE7128, 0x00B596E8), never past
/// the angle; the sign of `angle` is kept.
pub fn turn_step(angle: f32, dt: f32) -> f32 {
    let most = dt * 180.0 / (0.4 - 0.28 * angle.abs() / 180.0);
    angle.clamp(-most, most)
}

/// The item in `items` strictly nearest `leader` in xy under `NO_ENTRY_YET` (`f32::MAX`), with its index.
fn nearest_by<T>(items: impl IntoIterator<Item = T>, leader: Vec3, pos: impl Fn(&T) -> Vec3) -> Option<(usize, T)> {
    let mut best: Option<(usize, T, f32)> = None;
    for (i, item) in items.into_iter().enumerate() {
        let far = distance_2d(pos(&item), leader);
        let limit = best.as_ref().map_or(NO_ENTRY_YET, |b| b.2);
        if far < limit {
            best = Some((i, item, far));
        }
    }
    best.map(|(i, item, _)| (i, item))
}

/// The area's stage entry a line's cut stands on: of those with the line's name, the nearest to the party leader in xy,
/// the z term zeroed (`CCArea::FindNearestNamedEntry` 0x0067CDD0, `fldz; fmul` at 0x0067CEB6). The leader is the
/// party's +0x1E8 (`SetStageByTag` 0x007D2AA0), not the hero. The distance is the rounded one [`distance_2d`] measures
/// (the squares summed on the x87 stack and stored as a float, 0x0067CEBC, `_CIsqrt` stored as a float, 0x0067CEC9), so
/// two entries whose roots round alike are equals. An entry is taken only strictly nearer than the best so far (`test
/// ah, 0x41` at 0x0067CEE1), the best starting at [`NO_ENTRY_YET`]: the first of equals, and none at that distance or
/// past it.
pub fn nearest_entry_xy(entries: &[Vec3], leader: Vec3) -> Option<usize> {
    nearest_by(entries.iter().copied(), leader, |&p| p).map(|(i, _)| i)
}

/// The distance `FindNearestNamedEntry` starts its search from, the float at 0x00AF0D18 (0x0067CDDC): `f32::MAX`.
const NO_ENTRY_YET: f32 = f32::MAX;

/// An area's StageList entry as `CCArea::ReadAreaFields` (0x00682A70) keeps it (`CCArea.StageEntry`, 0x50 bytes at
/// +0x6A0): its XYZPosition at +0, its XYZWOrientation's `Quaternion::GetYAxis` at +0xC (the quaternion itself is not
/// kept), its Tag at +0x18. The TemplateResRef with ".stg" appended at +0x34 is never empty, so its length (+0x48),
/// which `SetStageByTag` tests (0x007D2B8C), is 0 only in `FindNearestNamedEntry`'s static no-entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StageEntry<'a> {
    pub tag: &'a str,
    pub at: Vec3,
    pub facing: Vec3,
}

/// `CutscenePlayer::SetStageByTag` (0x007D2AA0): the stage a line's cut is set on, its place and its turn about z, or
/// `None` for the exe's false (nothing set, 0x007D2C7D). A cut whose own file names no stage (`stage_res_ref`, its
/// CutsceneStageResRef 5017 kept at +0x48 by `Load`; `cmp dword ptr [esi+0x5c],0` at 0x007D2ADF) fails first, whatever
/// its line asks: such a cut was made in the world's frame, and plays there. Then an empty stage name fails, at the
/// speaker's place or not (0x007D2AED).
/// - At the speaker's place (+0x11D): the speaker's position, facing the way from it to the party leader (+0x1E8's
///   creature, `SUBPS` at 0x007D2B60) made unit by `Vector3::Normalized` (0x00451A30, (1, 0, 0) at 1e-6 squared or
///   under); a missing speaker fails (0x007D2B43) without falling back to the entries.
/// - Else the entry of the exact name nearest the leader ([`nearest_entry_xy`], `CCArea::FindNearestNamedEntry`
///   0x0067CDD0), none failing (0x007D2B90): its position and its facing vector.
///
/// The turn is `Vector3::ToAngle`'s degrees of the facing (0x004EE570, atan2(-x, y), so only its ground bearing counts)
/// times the double at 0x00AF14C0 rounded to a float (0x007D2BDB), `Quaternion::FromAxisAngle` about (0, 0, 1)
/// (0x004CBC40).
pub fn set_stage_by_tag(
    stage_res_ref: &str,
    stage: &str,
    at_speaker: bool,
    entries: &[StageEntry],
    leader: Vec3,
    speaker: Option<Vec3>,
) -> Option<(Vec3, crate::math::Quat)> {
    if stage_res_ref.is_empty() || stage.is_empty() {
        return None;
    }
    let (at, facing) = if at_speaker {
        let speaker = speaker?;
        (speaker, (leader - speaker).normalized())
    } else {
        let (_, e) = nearest_by(entries.iter().filter(|e| e.tag == stage), leader, |e| e.at)?;
        (e.at, e.facing)
    };
    let radians = crate::math::angle::degrees_to_radians(facing.to_angle());
    Some((at, crate::math::Quat::from_axis_angle(Vec3::Z, radians)))
}
