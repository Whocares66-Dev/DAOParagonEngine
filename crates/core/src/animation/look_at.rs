//! The look-at's rules (issue #392; creature/lookat.rs is the Bevy side): where a creature's body, head and eyes turn, how far and
//! how fast, who it glances at and the weights of the clips that show it. Lib-agent-2's reading of the engine (DAOLib
//! dev/ANIMATION.md "Look-at"), checked here in the exe: `PartLookAtController::Update` 0x007F53E0, `LookAt::Apply` 0x006CA990 and
//! `ApplyPart` 0x006CA150, `PartConfig::Load` 0x007F5C40, `LookAt::Update` 0x006CAD80 (the glance decision, the candidates, the
//! turn-speed multiplier), `GetObjectEyePlacement` 0x006CABF0, `FillAttackTargetSlot` 0x006CACD0.
//!
//! Angles are radians from the creature's facing: the yaw toward +x negative as the game measures it (0 straight ahead), the
//! pitch up positive.

use crate::conversation::cutscene::actor_realign::Realign;
use crate::math::angle::{RADIANS_PER_DEGREE, degrees_to_radians};
use crate::math::{Quat, Vec3};
use crate::random::Randoms;
use crate::world::game::Data;
use std::f32::consts::{PI, TAU};

/// m2da_base's table 229 (`look_at.gda`, the parts' settings) and 105 (`globals.gda`).
const TABLE_LOOK_AT: i32 = 229;
const TABLE_GLOBALS: i32 = 105;

/// The controllers' order in the look-at (`LookAt::GetPartConfig` 0x007F6350: the settings row is the index). `LookAt::Apply`
/// (0x006CA990) runs them the other way round, the body first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Eyes = 0,
    Head = 1,
    Body = 2,
}

/// A look-at table row as the file has it, in degrees and degrees a second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawRow {
    /// The animation rows of the centre, up and down clips.
    pub rows: [i32; 3],
    pub min_yaw: f32,
    pub max_yaw: f32,
    pub min_pitch: f32,
    pub max_pitch: f32,
    pub min_speed: f32,
    pub max_speed: f32,
    pub slow_angle: f32,
    pub fast_angle: f32,
    pub max_allowed_yaw: f32,
    pub max_allowed_pitch: f32,
}

/// A part's settings as `LookAt::PartConfig::Load` (0x007F5C40) leaves them: every angle and speed in radians, the slow and fast
/// angles as the cosine of half of them (so they compare with a quaternion's dot), and the most it may turn in yaw and in pitch
/// held to the range its clips cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PartConfig {
    /// +0, +4, +8: the animation rows of the centre, up and down clips.
    pub rows: [i32; 3],
    /// +0xC to +0x18: the range the clips cover.
    pub min_yaw: f32,
    pub max_yaw: f32,
    pub min_pitch: f32,
    pub max_pitch: f32,
    /// +0x1C, +0x20: the most the target may be turned from neutral, about the vertical and about a horizontal axis.
    pub allowed_yaw: f32,
    pub allowed_pitch: f32,
    /// +0x24, +0x28: the speeds, radians a second.
    pub min_speed: f32,
    pub max_speed: f32,
    /// +0x2C, +0x30: cos(angle / 2) of the slow and the fast angle.
    pub cos_slow: f32,
    pub cos_fast: f32,
}

impl PartConfig {
    /// `PartConfig::Load`'s arithmetic over a row's values: degrees to radians (the constant 0.017453279 at 0x00AF14C0); the slow
    /// and fast angles to cos(a / 2); then the most allowed is held to the least of itself (not under 0), the range's end and the
    /// range's start negated (0x007F5E43 to 0x007F5F9F), for yaw and for pitch.
    pub fn from_row(r: RawRow) -> Self {
        let rad = |d: f32| (f64::from(d) * RADIANS_PER_DEGREE) as f32;
        // The degree multiply (0x007F5DED, the double at 0x00AF14C0) is stored as a float, the 0.5 multiply (the double at
        // 0x00AE70F8) is stored as a float again (0x007F5DFB), and only then is _CIcos (0x007F5E03) taken.
        let cos_half = |d: f32| (f64::from(rad(d)) * 0.5) as f32;
        let cos_half = |d: f32| f64::from(cos_half(d)).cos() as f32;
        let (min_yaw, max_yaw, min_pitch, max_pitch) =
            (rad(r.min_yaw), rad(r.max_yaw), rad(r.min_pitch), rad(r.max_pitch));
        // The range's end is held to not under 0 again after the min with it (0x007F5E92 to 0x007F5E99), before the min with the
        // range's start negated.
        let held = |allowed: f32, max: f32, min: f32| max.min(allowed.max(0.0)).max(0.0).min(-min);
        Self {
            rows: r.rows,
            min_yaw,
            max_yaw,
            min_pitch,
            max_pitch,
            allowed_yaw: held(rad(r.max_allowed_yaw), max_yaw, min_yaw),
            allowed_pitch: held(rad(r.max_allowed_pitch), max_pitch, min_pitch),
            min_speed: rad(r.min_speed),
            max_speed: rad(r.max_speed),
            cos_slow: cos_half(r.slow_angle),
            cos_fast: cos_half(r.fast_angle),
        }
    }

    /// Part of `LookAt::EnsureConfigsLoaded`: `EnsureConfigsLoaded` (0x007F62F0) reading a part's row of table 229 (the IDs 0, 1 and 2 are the eyes, head and body, the
    /// `Controller` column naming them); none where the install has no such row.
    pub fn load_part_config(data: &dyn Data, which: Which) -> Option<Self> {
        let row = which as i32;
        let int = |c: &str| data.m2da_int(TABLE_LOOK_AT, c, row, "");
        let float = |c: &str| data.m2da_float(TABLE_LOOK_AT, c, row, "");
        Some(Self::from_row(RawRow {
            rows: [
                int("LookCenterAnimation")?,
                int("LookupAnimation")?,
                int("LookDownAnimation")?,
            ],
            min_yaw: float("MinAnimationYaw")?,
            max_yaw: float("MaxAnimationYaw")?,
            min_pitch: float("MinAnimationPitch")?,
            max_pitch: float("MaxAnimationPitch")?,
            min_speed: float("MinSpeed")?,
            max_speed: float("MaxSpeed")?,
            slow_angle: float("SlowAngle")?,
            fast_angle: float("FastAngle")?,
            max_allowed_yaw: float("MaxAllowedYaw")?,
            max_allowed_pitch: float("MaxAllowedPitch")?,
        }))
    }

    /// The three parts' settings, eyes, head, body.
    pub fn load_all(data: &dyn Data) -> Option<[Self; 3]> {
        Some([
            Self::load_part_config(data, Which::Eyes)?,
            Self::load_part_config(data, Which::Head)?,
            Self::load_part_config(data, Which::Body)?,
        ])
    }

    /// The shipped table's three rows (look_at.gda in the install's 2da.erf, read with ghilana), for a test.
    pub fn shipped() -> [Self; 3] {
        let row = |rows, min_speed, max_speed, slow, fast, yaw, pitch| RawRow {
            rows,
            min_yaw: -45.0,
            max_yaw: 45.0,
            min_pitch: -45.0,
            max_pitch: 45.0,
            min_speed,
            max_speed,
            slow_angle: slow,
            fast_angle: fast,
            max_allowed_yaw: yaw,
            max_allowed_pitch: pitch,
        };
        [
            Self::from_row(row([12, 13, 14], 360.0, 360.0, 10.0, 25.0, 20.0, 10.0)),
            Self::from_row(row([4, 5, 6], 20.0, 200.0, 20.0, 55.0, 45.0, 10.0)),
            Self::from_row(row([7, 8, 9], 96.0, 96.0, 10.0, 25.0, 45.0, 30.0)),
        ]
    }
}

/// What was last written to a part's clips (`SetWeight` 0xA5C840 and `SetTime` 0xA5C980, ctrl +0x30 to +0x3C): the weights of
/// the centre, up and down clips, and the time all three are set to, in seconds. It moves only when the controller writes
/// (see [`Controller::update`]), so it can trail the part's own turn by less than [`WRITE_THRESHOLD`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub weights: [f32; 3],
    pub time: f32,
}

/// The least a weight or the time must have moved from what was written for the clips to be written again (the double at
/// 0x00B10B98, tested at 0x007F58D8, 0x007F58FA, 0x007F591C and 0x007F593C). Each change is stored as a float and compared with
/// the double as it is, so a change of the float nearest 0.0001, just under it, is still too small.
pub const WRITE_THRESHOLD: f64 = 0.0001;

/// The step above which a part snaps to its target (the qword at 0x00AFFE90, compared at 0x007F5637): 0x3FF921FB60000000, the
/// float pi/2 widened (1.5707963705062866), not the double pi/2, so a step of exactly the float pi/2 still turns.
pub const SNAP_STEP: f64 = std::f32::consts::FRAC_PI_2 as f64;

/// One animation frame in seconds (`g_secondsPerAnimationFrame`): the clips' first frame is a placeholder, so a sweep's time runs
/// from here to the clip's end (`NormalizedToClipTime`, 0x007F53C0).
pub const FRAME_SECONDS: f32 = 1.0 / 30.0;

/// `PartLookAtController::NormalizedToClipTime` (0x007F53C0): the clips' time for `u`, the sweep's place from 0 at the least yaw
/// to 1 at the most: the sweep's length (`sweep_length`, the controller's +0x20, the clips' length less the placeholder frame)
/// times `u`, plus one frame (the double at 0x00B231B8, [`FRAME_SECONDS`] widened). The product is not rounded before the frame
/// is added (`FMUL` then `FADD` at 0x007F53C3 and 0x007F53C7); the sum is stored as a float once (`FSTP` 0x007F53CD).
pub fn normalized_to_clip_time(sweep_length: f32, u: f32) -> f32 {
    (f64::from(sweep_length) * f64::from(u) + f64::from(FRAME_SECONDS)) as f32
}

/// The sweep's length `PartLookAtController::StartClips` (0x007F5A20) stores (+0x20) for a part whose centre clip, the row
/// `center_row`, lasts `center_seconds`. It is the centre clip's length in whole milliseconds (`AnimBase::GetNodeLengthById`
/// 0x00A5F7A0 at 0x007F5AC8, [`super::get_node_length_by_id`]), in seconds (the double 0.001 at 0x00AE7118,
/// [`crate::ai::ai_slice::SECONDS_PER_MS`]), less the placeholder frame (the double at 0x00B231B8, [`FRAME_SECONDS`] widened).
/// It is worked wide and stored as a float once (0x007F5AD7 to 0x007F5AEE). The length is asked only of a clip the creature
/// has (the JZ at 0x007F5AB9), so it is the clip's own seconds in whole milliseconds by either of `GetNodeLengthById`'s
/// ways (`AnimClip::GetLengthMs` 0x00A38ED0, or `GetNodeLengthByName` 0x00A5EE50's truncation at 0x00A5EEA6).
pub fn start_clips_sweep_length(center_row: i32, center_seconds: f32) -> f32 {
    let ms = super::get_node_length_by_id(center_row, Some(center_seconds), true);
    (f64::from(ms) * crate::ai::ai_slice::SECONDS_PER_MS - f64::from(FRAME_SECONDS)) as f32
}

/// One part's controller: the exe's `PartLookAtController` (0x44 bytes; `Update` 0x007F53E0). It holds where the part is turned to
/// (a quaternion from the creature's facing), the speed it turns at (-1 for none begun), and the settings' speeds times the
/// look-at's multiplier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controller {
    pub config: PartConfig,
    /// The quaternion the part is at (+0x24 of the look-at's struct, +0x20 of the controller's).
    current: Quat,
    /// +0x10: the speed it turns at, only rising while a turn lasts.
    speed: f32,
    /// +8 and +0xC: the settings' speeds times the multiplier (`SetTurnSpeedMultiplier` 0x006C9F10).
    min_speed: f32,
    max_speed: f32,
    /// +0x20 where +0x1C (the creature has the part's centre clip, `HasAnimationById` 0x00A5D920) is set: the centre clip's length
    /// in seconds less the placeholder frame ([`start_clips_sweep_length`]). A part without clips stays at the identity.
    sweep_length: Option<f32>,
    /// What the clips were last given (+0x30 to +0x3C, all 0 as the constructor leaves them).
    written: Pose,
}

impl Controller {
    /// `PartLookAtController`'s constructor (0x007F5BC0: the settings' speeds, the turn speed -1, the identity quaternion, nothing
    /// written) and, where it has an owner, `StartClips` (0x007F5A20): `clip_length`, the centre clip's length in seconds, is
    /// `Some` where the creature has the part's centre clip (`HasAnimationById` of the centre row alone, 0x007F5A9C), the sweep
    /// then [`start_clips_sweep_length`], and one update with the identity and the write forced puts the clips at the centre
    /// (the playing itself is the host's, from [`Self::pose`]).
    pub fn new(config: PartConfig, clip_length: Option<f32>) -> Self {
        let mut c = Self {
            config,
            current: Quat::IDENTITY,
            speed: -1.0,
            min_speed: config.min_speed,
            max_speed: config.max_speed,
            sweep_length: clip_length.map(|l| start_clips_sweep_length(config.rows[0], l)),
            written: Pose::default(),
        };
        if clip_length.is_some() {
            c.step(0.0, Quat::IDENTITY, true);
        }
        c
    }

    /// Where the part is.
    pub fn current(&self) -> Quat {
        self.current
    }

    pub fn has_clips(&self) -> bool {
        self.sweep_length.is_some()
    }

    /// The yaw and the pitch of where the part is (`Quaternion::Yaw` 0x004EE310, `Pitch` 0x004EE370), radians.
    pub fn angles(&self) -> (f32, f32) {
        yaw_pitch(self.current)
    }

    /// What the part's clips were last given.
    pub fn pose(&self) -> Pose {
        self.written
    }

    /// The time the clips are at, in seconds.
    pub fn clip_time(&self) -> f32 {
        self.written.time
    }

    /// The part's blend timer back to -1.0 (+0x24, +0x68, +0xAC of the look-at: `Enable` 0x006CAB00, `ResetToNeutral` 0x006CAB90).
    pub fn forget_turn(&mut self) {
        self.speed = -1.0;
    }

    /// `PartLookAtController::StartClips` (0x007F5A20) on a controller that has run: where the part has its centre clip
    /// (`HasAnimationById` of the centre row, the byte at +0x1C) the clips are begun again and one update with a dt of 0, the
    /// part's own quaternion (+0x24 to +0x30, 0x007F5B72) and the write forced (`PUSH 1` at 0x007F5B75, the last argument of
    /// the `Update` call) puts them at where the part is. A part without clips does nothing (the JZ at 0x007F5AB9).
    ///
    /// Left: the exe asks `HasAnimationById` (0x007F5A9C) and the centre clip's length (0x007F5AC8) anew on each call, so a
    /// tree `CCCreature::ApplyAnimationTree` (0x006B5B30) has just added can give a part its clips or another length. Paragon's
    /// host reads a creature's look clips once, from its appearance's trees (`make`, crates/paragon/src/creature/lookat.rs),
    /// so the answer stored at [`Self::new`] is the one read here. The stops and plays of the three clip nodes (slot +0x60
    /// at 0x007F5A54 to 0x007F5A76, slot +0x58 at 0x007F5B12 to 0x007F5B70: the centre at weight 1, up and down at 0) are
    /// the host's too, which plays the clips from [`Self::pose`] as the forced update leaves it.
    pub fn start_clips(&mut self) {
        if self.sweep_length.is_some() {
            self.step(0.0, self.current, true);
        }
    }

    /// `SetTurnSpeedMultiplier` (0x006C9F10), one part's share: the settings' speeds times `k`, the turn in hand forgotten.
    pub fn set_turn_speed_multiplier(&mut self, k: f32) {
        self.min_speed = self.config.min_speed * k;
        self.max_speed = self.config.max_speed * k;
        self.speed = -1.0;
    }

    /// `PartLookAtController::Update` (0x007F53E0), given the quaternion the part is to look along (from the creature's facing): the
    /// target limited as the settings allow, the part turned toward it at a speed from the angle left to turn (a snap where
    /// the step passes a right angle or reaches it), its yaw and pitch held to the range the clips cover. The clips are written
    /// only when a weight or the time has moved by [`WRITE_THRESHOLD`] from what they were given, or when the write is forced
    /// (the fifth argument, which every caller of `LookAt::Apply`, 0x006CAB24, 0x006CAB69, 0x006CABBB, 0x006CB30A and 0x007D0E9A,
    /// passes as 0, and `StartClips` as 1). The write itself (`SetWeightById` 0x00A5C840 and `SetAnimationTimeById` 0x00A5C980
    /// on the creature's animation, 0x007F597C to 0x007F5A0A) is left to the host, which plays [`Self::pose`].
    pub fn update(&mut self, dt: f32, target: Quat) {
        self.step(dt, target, false);
    }

    fn step(&mut self, dt: f32, target: Quat, force: bool) {
        let Some(sweep_length) = self.sweep_length else {
            self.current = Quat::IDENTITY;
            return;
        };
        let cfg = self.config;
        let q = limit_target(target, &cfg);
        let dot = self.current.dot(q).abs();
        // Worked wide and stored as a float once (0x007F55BA to 0x007F55CD).
        let t = (1.0 - (f64::from(dot) - f64::from(cfg.cos_fast)) / (f64::from(cfg.cos_slow) - f64::from(cfg.cos_fast)))
            as f32;
        // Held to 0..1 by two compares (0x007F55D7, 0x007F55E4): not above 0, a NaN with it, is 0; then not below 1 is 1.
        let t = if t > 0.0 { t.min(1.0) } else { 0.0 };
        // Wide again, one store (0x007F55F9 to 0x007F5606).
        let candidate =
            ((f64::from(self.max_speed) - f64::from(self.min_speed)) * f64::from(t) + f64::from(self.min_speed)) as f32;
        // The speed only rises while a turn lasts: the one held is kept only where the candidate is below it (0x007F5611, the
        // `jp` after `test ah, 5`), so a NaN candidate replaces it.
        if candidate.partial_cmp(&self.speed) != Some(std::cmp::Ordering::Less) {
            self.speed = candidate;
        }
        let step = self.speed * dt;
        // The step is a float (stored at 0x007F562F), so its half (0x007F5648, stored as a float at 0x007F564E) is exact.
        if f64::from(step) > SNAP_STEP || (f64::from(step) * 0.5).cos() as f32 <= dot {
            self.current = q;
            self.speed = -1.0;
        } else {
            // The two forward axes (`GetYAxis`, each through `Vector3::Normalized`), their cross made unit the same way
            // (so two that are parallel turn about (1, 0, 0)), and the step about it on the left (0x007F53E0, the calls
            // from `GetYAxis` to `Quaternion::Normalize`).
            let to = q.y_axis().normalized();
            let from = self.current.y_axis().normalized();
            let axis = from.cross(to).normalized();
            self.current = (Quat::from_axis_angle(axis, step) * self.current).normalize();
        }
        let (yaw, pitch) = yaw_pitch(self.current);
        // The clamp's order is the exe's: the upper end wins where a range is upside down.
        let yaw = yaw.max(cfg.min_yaw).min(cfg.max_yaw);
        let pitch = pitch.max(cfg.min_pitch).min(cfg.max_pitch);
        self.current = Quat::from_yaw_pitch(yaw, pitch);
        // The pitch over the end of the range on its side (0x007F584B to 0x007F586A), the centre 1 less that (0x007F5872).
        // The divisions here and the sweep's are the exe's, unguarded: the shipped table's ranges are all -45..45.
        let (up, down) = if pitch > 0.0 {
            (pitch / cfg.max_pitch, 0.0)
        } else {
            (0.0, pitch / cfg.min_pitch)
        };
        // The yaw's place in its range, worked wide and stored as a float once (0x007F587D to 0x007F588C).
        let sweep =
            ((f64::from(yaw) - f64::from(cfg.min_yaw)) / (f64::from(cfg.max_yaw) - f64::from(cfg.min_yaw))) as f32;
        let now = Pose {
            weights: [1.0 - (up + down), up, down],
            time: normalized_to_clip_time(sweep_length, sweep),
        };
        // Kept only where every change is below the threshold (0x007F58D5 to 0x007F593C): a NaN change writes.
        let moved =
            |a: f32, b: f32| f64::from((a - b).abs()).partial_cmp(&WRITE_THRESHOLD) != Some(std::cmp::Ordering::Less);
        if force
            || moved(self.written.weights[0], now.weights[0])
            || moved(self.written.weights[1], now.weights[1])
            || moved(self.written.weights[2], now.weights[2])
            || moved(self.written.time, now.time)
        {
            self.written = now;
        }
    }
}

/// A rotation's yaw and pitch in radians, the controller's own measure: `Quaternion::Yaw` (0x004EE310) and `Pitch`
/// (0x004EE370), which answer degrees, each times the double at 0x00AF14C0 as `PartLookAtController::Update` takes them
/// (0x007F53E0).
fn yaw_pitch(q: Quat) -> (f32, f32) {
    (degrees_to_radians(q.yaw()), degrees_to_radians(q.pitch()))
}

/// The target limited as the controller limits it (`PartLookAtController::Update` 0x007F53E0, 0x007F5456 to 0x007F5599): one
/// limit on the whole rotation's angle, `a * MaxAllowedYaw + (1 - a) * MaxAllowedPitch`, where `a` is |z| of the normalised cross
/// product of the neutral forward and the target's (the constant at 0x00C11C80 is (0, 0, 1): read in the data), so a turn about
/// the vertical takes the yaw limit and one about a horizontal axis the pitch limit. A target whose |w| is under cos(limit / 2) is
/// rebuilt as that angle about the same axis (`FromAxisAngle` 0x004CBC40), taken to its yaw and pitch and put together again
/// with no roll.
pub fn limit_target(target: Quat, cfg: &PartConfig) -> Quat {
    // `GetYAxis` of the target and `Vector3::Normalized` (0x00451A30) of it and of the cross: a target looking straight
    // ahead or straight back has no cross, and its axis is (1, 0, 0).
    let ahead = target.y_axis().normalized();
    let axis = Vec3::Y.cross(ahead).normalized();
    let a = axis.z.abs();
    // Worked wide and stored as a float once (0x007F54D9 to 0x007F54E9).
    let limit =
        ((1.0 - f64::from(a)) * f64::from(cfg.allowed_pitch) + f64::from(cfg.allowed_yaw) * f64::from(a)) as f32;
    // Kept unless |w| is below the cosine (0x007F5528: `jp` after `test ah, 5`, so a NaN keeps it too).
    let cos = (f64::from(limit) * 0.5).cos() as f32;
    if target.w.abs().partial_cmp(&cos) != Some(std::cmp::Ordering::Less) {
        return target;
    }
    // `Quaternion::Pitch` and `Yaw` of the rebuilt turn, in degrees as `FromYawPitchRoll` takes them.
    let limited = Quat::from_axis_angle(axis, limit);
    Quat::from_yaw_pitch_roll(limited.yaw(), limited.pitch(), 0.0)
}

/// A yaw and a pitch as one turn, yaw about z then pitch about x (0x004EE200).
pub fn turn_of((yaw, pitch): (f32, f32)) -> Quat {
    Quat::from_yaw_pitch(yaw, pitch)
}

/// Which parts are on: the three bytes at +8 (eyes, head, body) and the alternate three at +0xB that the look-at uses while a shot
/// is loaded (+0xE; `LookAt::Apply` 0x006CA990). Made (`InitState` 0x006C9F80) with the eyes and head on and the body off in both;
/// the stance switch (`CCCreature::SetCombatTrees` 0x006A7F30) puts the eyes and head off in the first set for combat and on out of
/// it; the loaded shot's set has the body on and the eyes and head off (`end_shared.rs`: the projectile load sets it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switches {
    pub primary: [bool; 3],
    pub alternate: [bool; 3],
    /// +0xE: the alternate set is the one in use.
    pub loaded: bool,
}

impl Default for Switches {
    fn default() -> Self {
        Self {
            primary: [true, true, false],
            alternate: [true, true, false],
            loaded: false,
        }
    }
}

impl Switches {
    /// The set in use, eyes, head, body.
    pub fn in_use(&self) -> [bool; 3] {
        if self.loaded { self.alternate } else { self.primary }
    }

    /// Part of `CCCreature::SetCombatTrees`: `CCCreature::SetCombatTrees` (0x006A7F30): byte +0xA (body) is stored 0 (0x006A7FC7), bytes 8 and 9 are 1 out of combat and
    /// 0 in it (0x006A7FCA).
    pub fn set_parts_for_combat(&mut self, combat: bool) {
        // 0x006A7FC7: the body byte (+0xA) is stored 0, the eyes and head after it (0x006A7FCA).
        let [eyes, head, body] = &mut self.primary;
        *body = false;
        *eyes = !combat;
        *head = !combat;
    }
}

/// The |w| from which a part that is off counts as at neutral and is left as it is (`ApplyPart` 0x006CA150: the double at
/// 0x00AFF3D0, 0.9999, that the part's float |w| is compared with at 0x006CA1C3, so the test is made in double; a NaN is left too).
const AT_NEUTRAL_W: f64 = 0.9999;

/// The body, the head and the eyes of a creature: the three controllers `LookAt::Apply` (0x006CA990) runs in turn, each handed
/// what the one before left: the target times the conjugate of where that part now is (`ApplyPart` 0x006CA150).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parts {
    pub eyes: Controller,
    pub head: Controller,
    pub body: Controller,
    pub switches: Switches,
}

impl Parts {
    /// The three controllers for these settings (eyes, head, body) and the length in seconds of the centre clip of those that
    /// have one (`StartClips` 0x007F5A20).
    pub fn new(config: [PartConfig; 3], clip_lengths: [Option<f32>; 3]) -> Self {
        Self {
            eyes: Controller::new(config[0], clip_lengths[0]),
            head: Controller::new(config[1], clip_lengths[1]),
            body: Controller::new(config[2], clip_lengths[2]),
            switches: Switches::default(),
        }
    }

    /// The three parts' turns forgotten, where they are kept (`Enable` 0x006CAB00's three timers at -1.0).
    pub fn forget_turns(&mut self) {
        for c in [&mut self.eyes, &mut self.head, &mut self.body] {
            c.forget_turn();
        }
    }

    /// `LookAt::StartPartClips` (0x006C9EF0): `StartClips` of the three controllers (at +0x10, +0x54 and +0x98), the eyes', head's and
    /// body's, in the order the struct holds them.
    pub fn start_part_clips(&mut self) {
        for c in [&mut self.eyes, &mut self.head, &mut self.body] {
            c.start_clips();
        }
    }

    /// `SetTurnSpeedMultiplier` (0x006C9F10): all three.
    pub fn set_turn_speed_multiplier(&mut self, k: f32) {
        for c in [&mut self.eyes, &mut self.head, &mut self.body] {
            c.set_turn_speed_multiplier(k);
        }
    }

    /// `LookAt::Apply` (0x006CA990) with the target rotation: the body, the head and the eyes in turn. A part that is on is
    /// updated to the target it is handed; one that is off is sent to neutral (updated to the identity, unless it is there
    /// already, 0x006CA1AA, when it hands nothing on); either way the next part's target is this one's times the conjugate of
    /// where this one is. Answers what is left of the target after the three (the exe's local quaternion that `ApplyPart` updates
    /// in place, 0x006CAA41 `LEA EAX, [ESP + 0x10]`), which `Aim::finish_apply` tests.
    /// Not ported: `ApplyDegreeTuning` (0x007F5FB0, the call at 0x006CA9C0) rebuilds the parts' settings from their copies in
    /// degrees only with the byte 0x00C39099 set, which nothing in the game sets; the global enable byte 0x00C03944 (0x006CA9A3)
    /// is 1 in the data and written by nothing. The mode 0 exit (0x006CA996) is the callers', who hold the mode.
    pub fn apply(&mut self, target: Quat, dt: f32) -> Quat {
        let on = self.switches.in_use();
        let mut rest = target;
        for (c, on) in [
            (&mut self.body, on[2]),
            (&mut self.head, on[1]),
            (&mut self.eyes, on[0]),
        ] {
            if on {
                c.update(dt, rest);
            } else if f64::from(c.current.w.abs()) < AT_NEUTRAL_W {
                c.update(dt, Quat::IDENTITY);
            } else {
                continue;
            }
            rest = rest * c.current.conjugate();
        }
        rest
    }
}

/// The globals table's numbers the glances read (`GetGlobalFloat` of table 105, column Value; 0x00A2CD70): rows 0 and 1 the time
/// between decisions in ms, 2 the percent chance to look at the player, 3 to 6 the turn speed multipliers' ranges, 9 and 10 the
/// distance limits of the player-select and nearby-NPC slots. A row the install lacks reads 0, as the exe's default is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Globals {
    pub min_time: f32,
    pub max_time: f32,
    pub percent_player: f32,
    pub look_speed: (f32, f32),
    pub away_speed: (f32, f32),
    pub player_select_distance: f32,
    pub nearby_distance: f32,
    /// Rows 7 and 8 (`MIN_/MAX_DELAY_BEFORE_PLAYER_LOOKAT`, ms): the wait before the controlled creature looks at the object under
    /// the cursor (`GameModeExplore::UpdateCursorShape` 0x0070FED1-0x0070FF7C).
    pub hover_delay: (f32, f32),
}

impl Globals {
    pub fn load(data: &dyn Data) -> Self {
        let g = |row: i32| data.m2da_float(TABLE_GLOBALS, "Value", row, "").unwrap_or(0.0);
        Self {
            min_time: g(0),
            max_time: g(1),
            percent_player: g(2),
            look_speed: (g(3), g(4)),
            away_speed: (g(5), g(6)),
            player_select_distance: g(9),
            nearby_distance: g(10),
            hover_delay: (g(7), g(8)),
        }
    }

    /// The shipped globals.gda's values, for a test.
    pub fn shipped() -> Self {
        Self {
            min_time: 1500.0,
            max_time: 4000.0,
            percent_player: 70.0,
            look_speed: (0.75, 1.0),
            away_speed: (0.4, 0.6),
            player_select_distance: 25.0,
            nearby_distance: 5.0,
            hover_delay: (250.0, 500.0),
        }
    }

    /// The squared distance limits of the four candidate slots (`InitializeLookAtThresholds` 0x006C9E80, the array at
    /// 0x00C35784): the attack target's and slot 1's 65505.0, the player-select's and the nearby NPC's the globals squared.
    pub fn slot_limits(&self) -> [f32; 4] {
        [
            SLOT_LIMIT,
            SLOT_LIMIT,
            self.player_select_distance * self.player_select_distance,
            self.nearby_distance * self.nearby_distance,
        ]
    }
}

/// The squared distance of the first two slots (0x477FE100 = 65505.0, about 256 m).
pub const SLOT_LIMIT: f32 = 65505.0;

/// What `LookAt::FillAttackTargetSlot` (0x006CACD0) leaves in the `aimInfo` the eye placement functions take: the crust hook to try
/// first (+0, the front projectile's +0x4A8 when it has a target; 0 as the caller makes it otherwise), and the point to look at
/// in place of any object's eyes (+4, the projectile's destination when it has no target).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AimInfo {
    pub hook: u32,
    pub point: Option<Vec3>,
}

/// A model as the host last posed it, what `GetModelEyePlacement` (0x006CA450) reads of it: its crust hooks (id, world place,
/// world rotation; the first of an id is the node `FindCrustHookNode` finds) and its own world rotation.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelPose {
    pub hooks: Vec<(i32, Vec3, Quat)>,
    pub turn: Quat,
}

impl ModelPose {
    /// The pose the app's performer wrote into an object; a hook with no rotation given is no turn.
    pub fn of(posed: &crate::world::state::posed::Posed) -> Self {
        Self {
            hooks: posed
                .crust_nodes
                .iter()
                .enumerate()
                .map(|(i, (id, at))| (*id, *at, posed.crust_turns.get(i).map_or(Quat::IDENTITY, |q| *q)))
                .collect(),
            turn: posed.model_turn.unwrap_or(Quat::IDENTITY),
        }
    }
}

/// What the eye placement functions fill in, each part only where they write it (a part they leave is the caller's own).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyePlacement {
    /// outPos: the eyes.
    pub position: Vec3,
    /// outRot: the orientation there.
    pub rotation: Option<Quat>,
    /// outUp: the eye offset rotation.
    pub up: Option<Quat>,
}

/// The rotation `GetModelEyePlacement` turns a hook-5 node by, `s_modelEyeRotation` (0x00C35794), made by the static initializer
/// 0x00AD1570: `FromYawPitchRoll(yaw -180 (the float at 0x00B10810), pitch 0, roll -90 (0x00B10B8C))`.
pub fn model_eye_rotation() -> Quat {
    // The floats at 0x00B10810 (-180) and 0x00B10B8C (-90).
    Quat::from_yaw_pitch_roll(-180.0, 0.0, -90.0)
}

/// The crust hooks tried in turn when `aimInfo` names none that the model has (0x006CA4AC to 0x006CA4E6): node 5 (the one
/// whose rotation the offset is taken from), else 6, else 1.
pub const EYE_HOOKS: [i32; 3] = [5, 6, 1];

/// `LookAt::GetModelEyePlacement` (0x006CA450), through `GetModelEyePlacementThiscall` (0x006CAAD0). `aim`'s point answers first, for
/// any model (0x006CA46C: only the place). With no model, none. The node is the model's hook `aim.hook` when `aim` is given and
/// the model has it (the hook-5 flag stays clear), else hook 5 (flag set), 6, 1; none of them, none. The place is the node's
/// world place, the rotation the model's own, and the offset (`outUp`): when the hook-5 flag is set and the body part is off or has
/// no clips (0x006CA568 to 0x006CA597), `conj(model) * ((node * s_modelEyeRotation) * conj(head's rotation))` (0x006CA5BB to
/// 0x006CA643; the head's is the controller at +0x78), else no turn.
pub fn model_eye_placement(
    pose: Option<&ModelPose>,
    parts: Option<&Parts>,
    aim: Option<&AimInfo>,
) -> Option<EyePlacement> {
    if let Some(point) = aim.and_then(|a| a.point) {
        return Some(EyePlacement {
            position: point,
            rotation: None,
            up: None,
        });
    }
    let pose = pose?;
    let find = |id: i32| pose.hooks.iter().find(|(h, _, _)| *h == id);
    let [five, six, one] = EYE_HOOKS;
    let (node, hook5) = match aim.and_then(|a| find(a.hook as i32)) {
        Some(node) => (node, false),
        None => match find(five) {
            Some(node) => (node, true),
            None => (find(six).or_else(|| find(one))?, false),
        },
    };
    let up = match parts {
        Some(parts) if hook5 && !(parts.switches.in_use()[Which::Body as usize] && parts.body.has_clips()) => {
            let turned = (node.2 * model_eye_rotation()) * parts.head.current().conjugate();
            pose.turn.conjugate() * turned
        }
        _ => Quat::IDENTITY,
    };
    Some(EyePlacement {
        position: node.1,
        rotation: Some(pose.turn),
        up: Some(up),
    })
}

/// `LookAt::GetObjectEyePlacement` (0x006CABF0): the model's placement where it gives one, else (0x006CAC3F) the object's own place
/// (+0x120), the orientation `FromYawPitchRoll(ToAngle(facing), Elevation(facing), 0)` of its facing vector (+0x130), and no
/// turn.
pub fn object_eye_placement(
    pose: Option<&ModelPose>,
    position: Vec3,
    facing: Vec3,
    parts: Option<&Parts>,
    aim: Option<&AimInfo>,
) -> EyePlacement {
    model_eye_placement(pose, parts, aim).unwrap_or(EyePlacement {
        position,
        rotation: Some(Quat::from_yaw_pitch_roll(facing.to_angle(), facing.elevation(), 0.0)),
        up: Some(Quat::IDENTITY),
    })
}

/// `EC::Cutscene::Actor::GetModelPlacement` (0x007D07A0): a cut actor's eyes for its head tracking. It asks the actor's model
/// with no aim (`GetModelEyePlacement` 0x006CA450, the call at 0x007D07D9, `aimInfo` 0). Where the model gives none
/// (0x007D07E3), it gives the actor's own `position` (`Actor::GetPosition` 0x007CDD30, 0x007D07F3) and `orientation`
/// (`Actor::GetOrientation` 0x007CDEA0, 0x007D0809), whole and not just the yaw of its facing, and no turn for the offset
/// (`Vector4f::UnitW` 0x004CC020, 0x007D082B). `RealignOrientation` (0x007D0850) takes all three for the actor itself;
/// `ActionHeadtracking::Update` (0x007D0D00, the call at 0x007D0E13) asks only the place, of the actor looked at, and reads no
/// more of the answer.
///
/// Left: `resetFirst` (0x007D07B4, `ReleaseModelHandle` 0x007D0750), which `RealignOrientation` passes with the actor's +0x161 set.
/// It resets the engine's model (`ResetModel` 0x007CE410), releases the handle's references and clears +0x162
/// (`Realign::applied`). The host keeps no model handle: the pose is read new from the script world at each call. The cleared
/// +0x162 is read only by `RealignOrientation` with +0x161 clear, and the host makes that call once after a step's times, so the
/// next read follows the next `Step`'s own clear (0x007DD532).
pub fn get_model_placement(
    pose: Option<&ModelPose>,
    parts: Option<&Parts>,
    position: Vec3,
    orientation: Quat,
) -> EyePlacement {
    model_eye_placement(pose, parts, None).unwrap_or(EyePlacement {
        position,
        rotation: Some(orientation),
        up: Some(Quat::IDENTITY),
    })
}

/// Where another object's eyes are for the candidate slots (`GetObjectEyePlacement` with `aim`, outPos alone): its model's hook, else
/// its own place. The model is the object's whatever its class (`CCObject::GetCurrentModel` 0x006958D0 reads the AnimBase every
/// object with a model makes, `CreateAnimBase` 0x00694DB0, a placeable's too), so a placeable is aimed at its hook 5, 6 or 1, and
/// the slot's distance and in-front tests measure to it (`LookAt::Update` 0x006CAD80, LookAt.cpp:722). Of the install's 486
/// placeable models 278 have hook 1 and one (plc_dummystraw_01_0) hook 5; the rest have none and give their origin.
pub fn eyes_of(world: &crate::world::World, object: u32, aim: Option<&AimInfo>) -> Option<Vec3> {
    let (_, at, model) = (world.get(object)?, world.place(object)?, world.model_state(object)?);
    let pose = ModelPose::of(&model.posed);
    // The flat unit direction of its facing (`Vector3::FromAngle` 0x004EAE30 of `ToAngle`'s degrees).
    let facing = Vec3::from_angle(at.facing());
    Some(object_eye_placement(Some(&pose), at.position, facing, None, aim).position)
}

/// What `LookAt::FillAttackTargetSlot` (0x006CACD0) makes of a creature's attack-target slot (slot 0): `slot` the object it holds
/// (the creature's attack target, the combat data's +4, none for -1), and `aim` the `aimInfo` it fills. A loaded shot's front
/// projectile (+0x158's queue) decides: with a target (its +0x4C0 not -1) the slot is that id, even for an object gone from the
/// world, and `aim.hook` its +0x4A8; with none the slot is the creature itself and `aim.point` the projectile's destination
/// (+0x4E0).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AttackSlot {
    pub slot: Option<u32>,
    pub aim: AimInfo,
}

pub fn attack_slot(world: &crate::world::World, creature: u32) -> AttackSlot {
    let (Some(_), Some(loaded)) = (world.get(creature), world.loaded_shots(creature)) else {
        return AttackSlot::default();
    };
    let projectile = loaded.queue.first().and_then(|&id| world.projectile(id));
    match projectile {
        None => AttackSlot {
            slot: world.creature(creature).and_then(|c| c.combat.attack_target()),
            aim: AimInfo::default(),
        },
        Some(p) if p.target != crate::scripting::value::OBJECT_INVALID => AttackSlot {
            slot: Some(p.target),
            aim: AimInfo {
                hook: p.hook,
                point: None,
            },
        },
        Some(p) => AttackSlot {
            slot: Some(creature),
            aim: AimInfo {
                hook: 0,
                point: Some(p.point),
            },
        },
    }
}

/// The yaw from the creature's `facing` (radians about z) and the pitch to the point `p` seen from `eye`.
pub fn angles(eye: Vec3, facing: f32, p: Vec3) -> (f32, f32) {
    let d = [p.x - eye.x, p.y - eye.y, p.z - eye.z];
    let yaw = (f32::atan2(-d[0], d[1]) - facing + PI).rem_euclid(TAU) - PI;
    (yaw, f32::atan2(d[2], d[0].hypot(d[1])))
}

/// The four candidate slots in order (attack target, 1, player-select, glance), the first whose object is under its slot's squared
/// distance limit ([`Globals::slot_limits`], tested strictly) and in front of the creature: the dot product of `forward` (`LookAt::
/// Update` 0x006CAD80, 0x006CAFBA to 0x006CB0A8: (0, 1, 0) turned by the orientation times the eye offset, [`Aim::place`]) and the
/// unit direction to the object's eyes (`Vector3::Normalized` 0x00451A30, so a direction under 1 mm is (1, 0, 0)) is above 0. Each
/// slot comes with its object's eyes (none for an empty slot). The place of the one chosen is what the look-at is given as its
/// target (`SetTargetPosition` 0x006CA100); `Aim::recompute` makes the angles.
pub fn pick(eye: Vec3, forward: Vec3, slots: [Option<Vec3>; 4], limits: [f32; 4]) -> Option<Vec3> {
    slots.into_iter().zip(limits).find_map(|(place, limit)| {
        let p = place?;
        let d = p - eye;
        let near = (d.x * d.x + d.y * d.y + d.z * d.z) < limit;
        let way = d.normalized();
        let ahead = forward.dot(way) > 0.0;
        (near && ahead).then_some(p)
    })
}

/// `Lod::IsModelLevelAtMost2OrNull` (0x007C4970): whether `LookAt::Update` runs in full. `level` is the creature's model level of
/// detail (`GetModelLodLevel` 0x00695DE0: -1 for a model it has not, the dword at model +0x150 otherwise), none for no object
/// (a null pointer, 0x007C4973). True for none; false when the level is above 2 (the signed compare at 0x007C4982).
pub fn model_level_at_most_2_or_null(level: Option<i32>) -> bool {
    // 0x007C4970: CMP EAX, 2 (at 0x007C4982).
    level.is_none_or(|level| level <= 2)
}

/// What a look-at is doing (`LookAt` +0xDC): the mode `RecomputeTargetRotation` reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// 0: off.
    #[default]
    Off,
    /// 1: automatic, aimed at the target when there is one.
    Automatic,
    /// 2: returning to neutral (`ResetToNeutral` 0x006CAB90 runs one Apply in it).
    Returning,
}

/// The seconds `ResetToNeutral` (and `ResetToNeutralNoRestart` 0x006CAB40) hand their `Apply`: the float 0x461C3C00 (9999.0) it pushes at 0x006CABBB, long enough to snap every part.
const RESET_TO_NEUTRAL_DT: f32 = 9999.0;
/// The `LookAt::Apply` tail's bound on the leftover rotation's x (the double 0x00B10B98: 0.0001, as [`WRITE_THRESHOLD`]); the
/// float x is compared with it in double (0x006CAA68).
const RETURN_DONE_ABOVE: f64 = 0.0001;
/// The lower bound on the leftover rotation's w (the double 0x00AFF3D0: 0.9999), compared in double (0x006CAA9A).
const RETURN_DONE_W_MIN: f64 = 0.9999;
/// The upper bound on the leftover rotation's w (the double 0x00B10B90: 1.0001), compared in double (0x006CAA8D).
const RETURN_DONE_W_MAX: f64 = 1.0001;

/// The limit of the aim's yaw and pitch in degrees (the floats at 0x00B10B8C and 0x00B00618: -90 and 90).
pub const AIM_LIMIT_DEGREES: f32 = 90.0;

/// An aim angle held to [-90, 90] as `RecomputeTargetRotation` (0x006CA2F9 to 0x006CA38C) holds it: at or under -90, and a NaN
/// (the unordered compare takes the `<=` branch, 0x006CA343), is -90; at or over 90 is 90.
pub fn clamp_degrees(degrees: f32) -> f32 {
    if degrees <= -AIM_LIMIT_DEGREES || degrees.is_nan() {
        -AIM_LIMIT_DEGREES
    } else if AIM_LIMIT_DEGREES <= degrees {
        AIM_LIMIT_DEGREES
    } else {
        degrees
    }
}

/// The look-at's aim: the quaternion its three controllers are given (`LookAt` +0x15C), and what it is rebuilt from.
/// `LookAt::InitState` (0x006C9F80): mode off, no target, the neutral the identity (the constructors, 0x006CA690 and 0x006CA800),
/// the aim dirty, the look-at enabled and the eye offset not kept.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim {
    pub mode: Mode,
    /// +0x130 and +0x120: the target, a place; none is no target.
    target: Option<Vec3>,
    /// +0x134: the quaternion aimed at with no target (`SetNeutralOffset` 0x006C9FE0).
    neutral: Quat,
    /// +0x144: the aim is to be rebuilt.
    dirty: bool,
    /// +0x15C.
    rotation: Quat,
    /// +0x16C.
    pub enabled: bool,
    /// +0xE0: the creature's eyes (`SetEyePlacement` 0x006CA040).
    eye: Vec3,
    /// +0x100: the creature's orientation there, +0x110: the eye offset rotation, and +0xF0 their product, which the aim is taken
    /// from (the target is turned by its inverse).
    orientation: Quat,
    offset: Quat,
    reference: Quat,
    /// +0x16D: the offset is kept as it is, and not taken from the model's eye placement each update (`LookAt::Update`
    /// 0x006CAD80 passes none for it then). `GameModeDialog::ShowLine` (0x0068E6A0, 0x0068E6E4) sets it for a line's
    /// speaker and listener after clearing the offset; a conversation's end clears both (0x007F1071, 0x007F1083).
    keep_offset: bool,
    /// `CCCreature` +0x76C: the creature updates its look-at (`UpdateLookAt` 0x0069EAF0; `SetLookAtEnabled` 0x0069EA50).
    updating: bool,
}

impl Default for Aim {
    fn default() -> Self {
        Self {
            mode: Mode::Off,
            target: None,
            neutral: Quat::IDENTITY,
            dirty: true,
            rotation: Quat::IDENTITY,
            enabled: true,
            eye: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            offset: Quat::IDENTITY,
            reference: Quat::IDENTITY,
            keep_offset: false,
            // `CCCreature::CCCreature` (0x006B9ED0) writes the byte 1 (`MOV byte ptr [ESI + 0x76C], 1`, 0x006BA383; the 0x006BA385 the register named lies inside that instruction): it starts on.
            updating: true,
        }
    }
}

impl Aim {
    /// `SetNeutralOffset` (0x006C9FE0; `CCCreature::SetLookAtOffset` 0x0069EAC0 is the creature's call of it on its look-at): the neutral as a yaw
    /// and a pitch **in degrees** (roll 0), `Quaternion::FromYawPitchRoll` (0x004EE200), the aim to be rebuilt. It only aims while no slot has a
    /// target.
    pub fn set_neutral_offset(&mut self, yaw_degrees: f32, pitch_degrees: f32) {
        self.neutral = Quat::from_yaw_pitch_roll(yaw_degrees, pitch_degrees, 0.0);
        self.dirty = true;
    }

    /// `CCCreature::SetLookAtOffset` (0x0069EAC0), the creature's call of [`Self::set_neutral_offset`].
    pub fn set_look_at_offset(&mut self, yaw_degrees: f32, pitch_degrees: f32) {
        self.set_neutral_offset(yaw_degrees, pitch_degrees);
    }

    /// Whether the aim has a target (+0x130).
    pub fn is_aimed(&self) -> bool {
        self.target.is_some()
    }

    /// `SetTargetPosition` (0x006CA100): whether there is a target, and where when there is (the place is kept when none is
    /// given); the aim to be rebuilt.
    pub fn set_target_position(&mut self, target: Option<Vec3>) {
        if target.is_some() {
            self.target = target;
        }
        self.has_target(target.is_some());
    }

    fn has_target(&mut self, has: bool) {
        if !has {
            self.target = None;
        }
        self.dirty = true;
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// `SetEyePlacement` (0x006CA040): each given part is stored (the eyes, the creature's orientation there, the eye offset
    /// rotation), the reference is the orientation times the offset, and the aim is to be rebuilt.
    pub fn set_eye_placement(&mut self, eye: Option<Vec3>, orientation: Option<Quat>, offset: Option<Quat>) {
        self.eye = eye.unwrap_or(self.eye);
        self.orientation = orientation.unwrap_or(self.orientation);
        self.offset = offset.unwrap_or(self.offset);
        self.reference = self.orientation * self.offset;
        self.dirty = true;
    }

    /// `ClearEyeOffsetRotation` (0x006CA130): `SetEyePlacement(null, null, UnitW)`, the offset put to no turn.
    pub fn clear_eye_offset_rotation(&mut self) {
        self.set_eye_placement(None, None, Some(Quat::IDENTITY));
    }

    /// The placement `LookAt::Update` (0x006CAD80) gives each frame from the creature's model (`GetObjectEyePlacement`
    /// 0x006CABF0, 0x006CAE34 to 0x006CAE5E): its eyes and orientation, and the offset the model's eye hook gives (`model_offset`;
    /// the identity where the hook gives none), which a kept offset does not take (the exe passes no offset then and the one it
    /// keeps is its local identity). Returns the forward the candidates are tested against: (0, 1, 0) turned by the orientation
    /// times that offset (0x006CAE6B, `Multiply` 0x004CB640 then `RotateVector`).
    pub fn place(&mut self, eye: Vec3, orientation: Quat, model_offset: Quat) -> Vec3 {
        let offset = (!self.keep_offset).then_some(model_offset);
        self.set_eye_placement(Some(eye), Some(orientation), offset);
        (orientation * offset.unwrap_or(Quat::IDENTITY)).rotate(Vec3::new(0.0, 1.0, 0.0))
    }

    /// The placement `Actor::RealignOrientation` (0x007D0850) gives a cut's head tracking each step: the eyes and the orientation from
    /// `GetModelPlacement` (0x007D07A0, the call at 0x007D091A), the model's eye offset `model_offset` passed only when the actor's
    /// flags say so ([`Realign::realign_orientation`], the dot of the offset with the one held, `Dot4`
    /// 0x004CB3B0), else none, which leaves the held offset (`SetEyePlacement` 0x006CA040, the call at 0x007D09A7).
    pub fn realign_placement(&mut self, eye: Vec3, orientation: Quat, model_offset: Quat, realign: &mut Realign) {
        let offset = realign
            .realign_orientation(model_offset.dot(self.offset))
            .then_some(model_offset);
        self.set_eye_placement(Some(eye), Some(orientation), offset);
    }

    /// A line's speaker or listener (`GameModeDialog::ShowLine` 0x0068E694 to 0x0068E6E4): the offset cleared and kept so.
    pub fn hold_clear_offset(&mut self) {
        self.clear_eye_offset_rotation();
        self.keep_offset = true;
    }

    /// A conversation's end for a participant (`Conversation::~Conversation` 0x007F1071, 0x007F1083): the offset cleared and
    /// no longer kept.
    pub fn release_offset(&mut self) {
        self.clear_eye_offset_rotation();
        self.keep_offset = false;
    }

    /// `RecomputeTargetRotation` (0x006CA250), when the aim is dirty: in automatic mode with a target, the direction from the
    /// eyes to it (`Vector3::Normalized` 0x00451A30, (1, 0, 0) under 1 mm) as a yaw and a pitch in degrees (`ToAngle`, `Elevation`) made one
    /// quaternion (`FromYawPitchRoll`), left-multiplied by the conjugate of the reference (0x006CA2D5 to 0x006CA2E6: the reference
    /// on the left) and normalized (`Quaternion::Normalize` 0x0068CB00); that product's yaw and pitch in degrees each held to
    /// [-90, 90] ([`clamp_degrees`]), and made a quaternion again; with no target the neutral; in any other mode the identity.
    /// Clears the dirty byte and returns the aim.
    pub fn recompute_target_rotation(&mut self) -> Quat {
        if !self.dirty {
            return self.rotation;
        }
        self.rotation = match (self.mode, self.target) {
            (Mode::Automatic, Some(t)) => {
                let eye = self.eye;
                let d = (t - eye).normalized();
                let aim = Quat::from_yaw_pitch_roll(d.to_angle(), d.elevation(), 0.0);
                let turned = (self.reference.conjugate() * aim).normalize();
                Quat::from_yaw_pitch_roll(clamp_degrees(turned.yaw()), clamp_degrees(turned.pitch()), 0.0)
            }
            (Mode::Automatic, None) => self.neutral,
            _ => Quat::IDENTITY,
        };
        self.dirty = false;
        self.rotation
    }

    /// `LookAt::Disable` (0x006C9E60): a look-at that is on (mode not 0) goes to returning (mode 2) and its aim is to be rebuilt, which
    /// is neutral (`RecomputeTargetRotation` makes the identity of any mode but 1). The next `Apply` turns the parts toward it.
    pub fn disable(&mut self) {
        if self.mode != Mode::Off {
            self.mode = Mode::Returning;
            self.dirty = true;
        }
    }

    /// The tail of `LookAt::Apply` (0x006CA990, 0x006CAA59 to 0x006CAAA7): in returning mode (2), once what the three parts left of
    /// the aim (`rest`, [`Parts::apply`]'s answer) is near neutral, its x under 0.0001 (the compare at 0x006CAA75, a signed
    /// one, not an absolute value, and the only component of the three xyz that is tested) and its w over 0.9999 and under 1.0001
    /// (0x006CAA9A, 0x006CAA8D; the doubles at 0x00AFF3D0, 0x00B10B90, 0x00B10B98), the mode is 0, off: the parts stay where that
    /// `Apply` left them until the look-at is resumed. A NaN in either leaves the mode as it is (the unordered compare exits,
    /// 0x006CAA8D's JP, and 0x006CAA75's JNZ on C3). The x compare is made three times on the same two registers (0x006CAA6E,
    /// 0x006CAA77, 0x006CAA80): one test.
    pub fn finish_apply(&mut self, rest: Quat) {
        let (x, w) = (f64::from(rest.x), f64::from(rest.w));
        if self.mode == Mode::Returning && x < RETURN_DONE_ABOVE && RETURN_DONE_W_MIN < w && w < RETURN_DONE_W_MAX {
            self.mode = Mode::Off;
        }
    }

    /// `LookAt::Apply` (0x006CA990) once for each of `steps`, its length the dt, in order: the look steps a cut's head tracking
    /// takes in one update (`ActionHeadtracking::Update` 0x007D0D00, the CALL at 0x007D0E9A in its loop), or a creature's one
    /// of a frame. Each makes the aim, turns the parts and tests the return's end; an `Apply` of a look-at that is off (mode
    /// 0, the test at 0x006CA996) does nothing, so none follows a step that ended it.
    pub fn apply_steps(&mut self, parts: &mut Parts, steps: &[f32]) {
        for &dt in steps {
            if self.mode == Mode::Off {
                break;
            }
            let rest = parts.apply(self.recompute_target_rotation(), dt);
            self.finish_apply(rest);
        }
    }

    /// `Enable` (0x006CAB00, from `ResumeLookAt` 0x006A0040 and `ResetToNeutral`): a look-at not in mode 1 goes to mode 1 with the aim
    /// dirty, one `Apply` with a dt of 0 follows (0x006CAB24), and the three parts' turns are forgotten (the timers at +0x24, +0x68,
    /// +0xAC to -1.0: 0x006CAB29 to 0x006CAB3A). In mode 1 already it does nothing.
    pub fn enable(&mut self, parts: &mut Parts) {
        if self.mode != Mode::Automatic {
            self.mode = Mode::Automatic;
            self.dirty = true;
            parts.apply(self.recompute_target_rotation(), 0.0);
            parts.forget_turns();
        }
    }

    /// `ResetToNeutral` (0x006CAB90): when the look-at is on, the mode is Returning and the aim dirty (0x006CAB9C's test, skipped
    /// for mode 0); then one `Apply` (0x006CABBB) with a dt of 9999 s, which does nothing in mode 0 (the first test of
    /// `LookAt::Apply`, 0x006CA990: the parts stay as they are, so a part left turned is not snapped) and otherwise snaps every part to neutral
    /// with the aim a returning look-at has. The global enable `Apply` also tests (the byte 0x00C03944) is set in the data (1)
    /// and written by nothing, so it never stops it. The parts' turns are forgotten, the mode goes off, and an automatic
    /// look-at is enabled again (`Enable`, 0x006CAB00: `CMP EDI, 1` at 0x006CABC6 and the tail jump at 0x006CABE5, the state
    /// being 0 by then).
    pub fn reset_to_neutral(&mut self, parts: &mut Parts) {
        let was = self.mode;
        self.reset_to_neutral_no_restart(parts);
        if was == Mode::Automatic {
            self.enable(parts);
        }
    }

    /// `LookAt::ResetToNeutralNoRestart` (0x006CAB40): `ResetToNeutral` (above) without its tail: a look-at that is on has its mode Returning
    /// and the aim dirty (the `CMP [ESI + 0xDC], 0` test), one `Apply` (which does nothing in mode 0) snaps every part to neutral, the mode goes off and the
    /// parts' turns are forgotten (+0x24, +0x68, +0xAC at -1.0), and an automatic look-at is not enabled again.
    pub fn reset_to_neutral_no_restart(&mut self, parts: &mut Parts) {
        if self.mode != Mode::Off {
            self.mode = Mode::Returning;
            self.dirty = true;
            parts.apply(self.recompute_target_rotation(), RESET_TO_NEUTRAL_DT);
        }
        parts.forget_turns();
        self.mode = Mode::Off;
    }

    /// `CCCreature::SetLookAtEnabled` (0x0069EA50): turning it off, from on, returns the look-at to neutral; the byte is then
    /// set either way. While it is off the look-at is not updated at all (`UpdateLookAt` 0x0069EAF0), and turning it on does
    /// nothing else.
    pub fn set_look_at_enabled(&mut self, on: bool, parts: &mut Parts) {
        if self.updating && !on {
            self.reset_to_neutral(parts);
        }
        self.updating = on;
    }

    /// Whether the creature updates its look-at (`UpdateLookAt` 0x0069EAF0).
    pub fn is_updating(&self) -> bool {
        self.updating
    }
}

/// What the camera asks of the controlled creature's resting look (`GameModeExplore::UpdateLookAtOffset` 0x0070B7D0, each frame from
/// `UpdateCamera` 0x0070B6C0), as the (yaw, pitch) in degrees it hands `SetLookAtOffset`: the camera rig's heading and pitch
/// (`view` the way the rig looks, the quaternion at rig +0x90's yaw and pitch) minus the creature's facing (`facing`, CCObject
/// +0x130: `Vector3::ToAngle` 0x004EE570 = atan2(-x, y) and `Elevation` 0x004EE5A0 = atan2(z, hypot(x, y))), each brought into
/// -180..180 (`Angle::Wrap`). Both are 0 with no rig (`view` none), under `FreeLookMode` (input 25), and when the yaw is more than 120
/// degrees off (double 0x00AFE6B8); the pitch alone is 0 where the camera is above the roof cutoff (`above_roof_cutoff`: the
/// explore controller's slot 0x38, `CameraControllerExplore::IsCameraAboveRoofCutoff` 0x0076F6E0, the rig's place more than the
/// area's cutoff height over the orbit's focus; not the tactical view's flag, which is the slots 0x3C and 0x44).
/// The rig quaternion's `Quaternion::Yaw` (0x004EE310) is atan2(-2(xy - wz), 1 - 2(x^2 + z^2)) times 180/pi (the doubles -2.0 at 0x00AF2660
/// and 57.29578 at 0x00AF0E50), the y axis `GetYAxis` (0x004CBD30) gives, through `ToAngle`'s atan2(-x, y); `Pitch` (0x004EE370) is the
/// same axis' `Elevation`: `view` is that axis.
pub fn controlled_look_offset(
    view: Option<Vec3>,
    facing: Vec3,
    free_look: bool,
    above_roof_cutoff: bool,
) -> (f32, f32) {
    let Some(view) = view.filter(|_| !free_look) else {
        return (0.0, 0.0);
    };
    let pitch = crate::math::angle::wrap_degrees(
        view.elevation() - facing.elevation(),
        -crate::math::angle::HALF_TURN,
        crate::math::angle::HALF_TURN,
    );
    let yaw = crate::math::angle::wrap_degrees(
        view.to_angle() - facing.to_angle(),
        -crate::math::angle::HALF_TURN,
        crate::math::angle::HALF_TURN,
    );
    if yaw.abs() > 120.0 {
        return (0.0, 0.0);
    }
    (yaw, if above_roof_cutoff { 0.0 } else { pitch })
}

/// `LookAt::SetTargetSlot` (0x006CA950, through `CCCreature::SetLookAtTarget` 0x0069EAA0): what a look-at slot (+0x14C + 4 x slot)
/// holds when `object` is put in it by the creature `own`: the object, but none where it is the creature itself (-1 stored,
/// 0x006CA963 to 0x006CA969), so a creature is never its own target.
pub fn set_target_slot(own: u32, object: u32) -> Option<u32> {
    (object != own).then_some(object)
}

/// What the cursor's hover does to the controlled creature's look-at slot 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot2 {
    /// `SetLookAtTarget(id, 2)`.
    Set(u32),
    /// `SetLookAtTarget(-1, 2)`.
    Clear,
}

/// The explore mode's cursor hover timer (`GameModeExplore::UpdateCursorShape` 0x0070F600, 0x0070FE21-0x0070FF82): +0x9C the object
/// hovered last frame and +0xB0 the countdown, in ms, to looking at it. Slot 2's other writer is `SelectTarget` (0x0070D147); the
/// last of the two wins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorHover {
    hovered: Option<u32>,
    /// +0xB0: ms left; -1 once the look was given (not repeated).
    countdown: i32,
}

impl CursorHover {
    /// One frame with `under` the object under the cursor (+0xCC, with its stealth word +0x7F0 nonzero as the flag), none when the
    /// cursor is on the ground or the interface. The same object counts the delay down by the frame's ms (truncated, 0x0070FE5E) and, a frame after it
    /// is at 0, gives the look, once; another object is remembered with a fresh delay, `RandomBelow(max - min)
    /// + min` ms (globals rows 8 and 7), unless it is stealthed, which clears the look.
    pub fn update(
        &mut self,
        dt: f32,
        under: Option<(u32, bool)>,
        globals: &Globals,
        rng: &mut Randoms,
    ) -> Option<Slot2> {
        let Some((id, stealthed)) = under else {
            return self.clear_cursor_look_target();
        };
        if self.hovered == Some(id) {
            // 0x0070FE4F: a countdown of 1 or more is counted down by the step's ms (`FMUL` by 1000.0, 0x00AEBC00, `_ftol`'s
            // truncation, 0x0070FE58) and held at 0 (0x0070FE67 to 0x0070FE74), the look not given in that frame; a countdown
            // of 0 gives it (0x0070FE7F to 0x0070FE9E) and goes to -1.
            if self.countdown > 0 {
                self.countdown = (self.countdown - (dt * 1000.0) as i32).max(0);
            } else if self.countdown == 0 {
                self.countdown = -1;
                return Some(Slot2::Set(id));
            }
            return None;
        }
        self.hovered = Some(id);
        if stealthed {
            return self.clear_cursor_look_target();
        }
        let (least, most) = (globals.hover_delay.0 as i32, globals.hover_delay.1 as i32);
        self.countdown = rng.random_below((most - least).max(0) as u32) as i32 + least;
        None
    }

    /// `ClearCursorLookTarget` (0x0070BF00): with an object remembered, forgets it and clears slot 2; else nothing (so the cursor
    /// never undoes what `SelectTarget` put there). Called too from the mode's enter and leave.
    pub fn clear_cursor_look_target(&mut self) -> Option<Slot2> {
        self.hovered.take().map(|_| Slot2::Clear)
    }
}

/// A creature's glances (`LookAt::Update` 0x006CAD80): who it looks at (slot 3), the milliseconds to its next decision, and the
/// multiplier on its turn speeds. Its random numbers are the engine's two streams ([`Randoms`]): the decision's roll and the
/// time to the next from the shared stream (`RandomBelow` 0x0053DF70), the multiplier on gaining a target from the look-at's own
/// (`s_randomSeed`, 0x00C35780) and on losing one from the shared stream again (`RandomUnitFloat` 0x0053DEF0).
#[derive(Clone, Debug)]
pub struct Glance {
    /// The object it glances at (slot 3 of the four candidate slots, `LookAt::SetTargetSlot` 0x006CA950).
    pub target: Option<u32>,
    /// +0x148: the milliseconds to its next glance decision (the made look-at has 0, so the first frame decides).
    pub next: i32,
    /// The multiplier on its turn speeds (`SetTurnSpeedMultiplier`).
    pub multiplier: f32,
}

impl Default for Glance {
    fn default() -> Self {
        Self {
            target: None,
            next: 0,
            multiplier: 1.0,
        }
    }
}

impl Glance {
    /// The glance decision of the automatic mode: the controlled creature has none (its slot 3 is cleared); a creature whose slot 3
    /// is empty or the controlled creature's counts its countdown down (the frame's milliseconds, truncated) and at 0 rolls 0 to 99:
    /// under the percent chance (70) it looks at the controlled creature if it was not, and under half of it goes on looking if it
    /// was; otherwise it looks away. The next decision is a draw below the span of the two times, plus the least (1500 to 3999 ms).
    /// A slot 3 holding anything else is left alone and counts nothing.
    pub fn decide(&mut self, dt: f32, controlled: bool, player: u32, globals: &Globals, rng: &mut Randoms) {
        if controlled {
            self.target = None;
            return;
        }
        if self.target.is_some() && self.target != Some(player) {
            return;
        }
        if self.next >= 1 {
            // The float dt times the double 1000 (0x006CAF47), truncated (`_ftol2_sse` 0x008E34F0).
            self.next -= (f64::from(dt) * 1000.0) as i32;
            return;
        }
        let roll = rng.random_below(100) as i32;
        let percent = globals.percent_player as i32;
        let looking = self.target == Some(player);
        let keep = if looking { roll < percent >> 1 } else { roll < percent };
        self.target = keep.then_some(player);
        let (least, most) = (globals.min_time as i32, globals.max_time as i32);
        self.next = rng.random_below((most - least).max(0) as u32) as i32 + least;
    }

    /// The tail of `LookAt::Update` (0x006CAD80, 0x006CB1AB to 0x006CB2FC), run by every update of a near owner whatever the mode
    /// (the mode 1 block only finds the target, 0x006CAE34): the multiplier on the turn speeds is drawn as a target is acquired
    /// (`least + (most - least) * r` of the look-at's own stream, 0.75 to 1) or lost (0.4 to 0.6, the shared stream's unit), against
    /// whether the aim had one (+0x130, [`Aim::is_aimed`], which a far update's `SetTargetPosition` clears too), and set on the parts
    /// (`SetTurnSpeedMultiplier` 0x006C9F10); then the target is the aim's (`SetTargetPosition` 0x006CA100 at 0x006CB2FC). Returns
    /// the multiplier when one was drawn. The two globals are floats and so is the unit (stored as one at 0x006CB221 and
    /// 0x0053DF1A), but their difference, its product with the unit and the sum are carried in double (the `FSTP double` at
    /// 0x006CB1EE, 0x006CB229, 0x006CB2AE and 0x006CB2BE) and rounded to a float once, at the end (0x006CB247, 0x006CB2DC).
    pub fn acquire(
        &mut self,
        aim: &mut Aim,
        parts: &mut Parts,
        target: Option<Vec3>,
        globals: &Globals,
        rng: &mut Randoms,
    ) -> Option<f32> {
        let between = |(least, most): (f32, f32), unit: f32| {
            (f64::from(least) + (f64::from(most) - f64::from(least)) * f64::from(unit)) as f32
        };
        let had = aim.is_aimed();
        let changed = if !had && target.is_some() {
            Some(between(globals.look_speed, rng.look_at_unit()))
        } else if had && target.is_none() {
            Some(between(globals.away_speed, rng.random_unit_float()))
        } else {
            None
        };
        if let Some(k) = changed {
            self.multiplier = k;
            parts.set_turn_speed_multiplier(k);
        }
        aim.set_target_position(target);
        changed
    }
}

/// The dt `LookAt::Update` (0x006CAD80) applies an aimed automatic look-at with when its owner's model is above level of
/// detail 2, so it reaches neutral at once (0x006CADE8).
pub const FAR_SNAP_SECONDS: f32 = 9999.0;

/// What a creature's look-at does this frame before its target is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookStep {
    /// Nothing runs: the parts stay where they are.
    Hold,
    /// Applied toward neutral for [`FAR_SNAP_SECONDS`].
    Snap,
    /// Applied with no target: the aim eases to neutral.
    Neutral,
    /// The look-at runs and chooses its target.
    Run,
}

/// `CCCreature::UpdateLookAt` (0x0069EAF0) and the head of `LookAt::Update` (0x006CAD80), in the exe's order. The creature's
/// updating byte (+0x76C) is tested first, and with it zero nothing runs at all (the JZ at 0x0069EAFA, before
/// `LookAt::Update` is called at 0x0069EB16). Then a dead owner returns at once (0x006CADD3). An owner whose model is above
/// level of detail 2 is applied to neutral at once if it is automatic and aimed, else left (0x006CADE8). Returning (mode 2)
/// makes no placement, decision or candidate (they are in the mode 1 block, 0x006CADFD), so it applies toward neutral.
pub fn update_look_at(updating: bool, dead: bool, far: bool, automatic_aimed: bool, returning: bool) -> LookStep {
    if !updating || dead {
        LookStep::Hold
    } else if far {
        if automatic_aimed {
            LookStep::Snap
        } else {
            LookStep::Hold
        }
    } else if returning {
        LookStep::Neutral
    } else {
        LookStep::Run
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a range of 45 degrees either way.
    const RANGE: f32 = 45.0;
    /// Fixture: a range's end below 0.
    const NEGATIVE_END: f32 = -10.0;
    /// Fixture: the slow angle.
    const SLOW: f32 = 10.0;
    /// Fixture: the fast angle.
    const FAST: f32 = 25.0;
    /// Fixture: the most allowed in yaw.
    const ALLOWED_YAW: f32 = 20.0;
    /// Fixture: the most allowed in pitch.
    const ALLOWED_PITCH: f32 = 10.0;

    /// Fixture: a globals table holding only the given rows of its Value column.
    fn global_rows(rows: Vec<(i32, f32)>) -> crate::test_support::TableRows {
        rows.into_iter()
            .fold(crate::test_support::TableRows::default(), |t, (row, value)| {
                t.float(TABLE_GLOBALS, "Value", row, value)
            })
    }

    /// `Animation::InitializeLookAtThresholds` (0x006C9E80): the attack target's slot and slot 1 are limited to 65505.0
    /// squared metres (the float at 0x00B07ECC, stored at 0x006C9E88 and 0x006C9E8E), whatever the globals hold.
    #[test]
    fn initialize_look_at_thresholds_0x006c9e80_holds_the_first_two_slots_at_65505() {
        for globals in [
            Globals::load(&global_rows(vec![(9, 3.0), (10, 2.0)])),
            Globals::load(&global_rows(Vec::new())),
        ] {
            let limits = globals.slot_limits();
            assert_eq!(limits[0], SLOT_LIMIT);
            assert_eq!(limits[1], SLOT_LIMIT);
        }
        assert_eq!(SLOT_LIMIT, f32::from_bits(0x477F_E100));
    }

    /// `Animation::InitializeLookAtThresholds` (0x006C9E80): the player-select slot's limit is the square of global row 9
    /// (`GetGlobalFloat(9, Value)` at 0x006C9EAC, squared at 0x006C9EBC).
    #[test]
    fn initialize_look_at_thresholds_0x006c9e80_squares_row_9_for_the_player_select_slot() {
        let limits = Globals::load(&global_rows(vec![(9, 3.0), (10, 2.0)])).slot_limits();
        assert_eq!(limits[2], 9.0);
    }

    /// `Animation::InitializeLookAtThresholds` (0x006C9E80): the nearby-NPC slot's limit is the square of global row 10
    /// (0x006C9ED0, squared at 0x006C9EDD); rows 9 and 10 are not swapped.
    #[test]
    fn initialize_look_at_thresholds_0x006c9e80_squares_row_10_for_the_nearby_slot() {
        let limits = Globals::load(&global_rows(vec![(9, 3.0), (10, 2.0)])).slot_limits();
        assert_eq!(limits[3], 4.0);
        assert_eq!(limits[2], 9.0);
    }

    /// `Animation::InitializeLookAtThresholds` (0x006C9E80): a row 9 or 10 the globals table lacks reads the default 0.0
    /// (FLDZ at 0x006C9EA0 and 0x006C9EC4), so that slot's limit is 0.
    #[test]
    fn initialize_look_at_thresholds_0x006c9e80_takes_a_missing_row_as_0() {
        let limits = Globals::load(&global_rows(vec![(10, 2.0)])).slot_limits();
        assert_eq!(limits[2], 0.0);
        assert_eq!(limits[3], 4.0);
        let limits = Globals::load(&global_rows(vec![(9, 3.0)])).slot_limits();
        assert_eq!(limits[2], 9.0);
        assert_eq!(limits[3], 0.0);
    }

    /// `PartConfig::Load` (0x007F5C40): a range's end below 0 holds the allowed turn at 0 (0x007F5E92 to 0x007F5E99), and the slow
    /// and fast angles halve through a float before the cosine (0x007F5DF5, 0x007F5DFB, 0x007F5E03).
    #[test]
    fn part_config_load_holds_the_allowed_turn_and_rounds_the_half_angles() {
        let row = RawRow {
            rows: [0; 3],
            min_yaw: -RANGE,
            max_yaw: NEGATIVE_END,
            min_pitch: -RANGE,
            max_pitch: RANGE,
            min_speed: 0.0,
            max_speed: 0.0,
            slow_angle: SLOW,
            fast_angle: FAST,
            max_allowed_yaw: ALLOWED_YAW,
            max_allowed_pitch: ALLOWED_PITCH,
        };
        let c = PartConfig::from_row(row);
        assert_eq!(c.allowed_yaw, 0.0);
        assert_eq!(c.allowed_pitch, degrees_to_radians(ALLOWED_PITCH));
        let half = (f64::from(degrees_to_radians(SLOW)) * 0.5) as f32;
        assert_eq!(c.cos_slow, f64::from(half).cos() as f32);
    }

    /// Fixture: a look-at table's one row, `row`, its clip rows and its float columns by name.
    fn look_at_row(row: i32, ints: [(&str, i32); 3], floats: Vec<(&str, f32)>) -> crate::test_support::TableRows {
        let table = ints
            .into_iter()
            .fold(crate::test_support::TableRows::default(), |t, (column, value)| {
                t.int(TABLE_LOOK_AT, column, row, value)
            });
        floats
            .into_iter()
            .fold(table, |t, (column, value)| t.float(TABLE_LOOK_AT, column, row, value))
    }

    /// Fixture: a row of plain values, the range 45 degrees either way.
    fn plain_row() -> RawRow {
        RawRow {
            rows: [0; 3],
            min_yaw: -RANGE,
            max_yaw: RANGE,
            min_pitch: -RANGE,
            max_pitch: RANGE,
            min_speed: 30.0,
            max_speed: 150.0,
            slow_angle: SLOW,
            fast_angle: FAST,
            max_allowed_yaw: ALLOWED_YAW,
            max_allowed_pitch: ALLOWED_PITCH,
        }
    }

    /// LookAt::PartConfig::Load 0x007F5C40: the centre, up and down clip rows are the part's row's integers (slot +0x28 at
    /// 0x007F5C5F, 0x007F5C72, 0x007F5C85, into +0, +4, +8), kept as they are; the floats are read from the same row.
    #[test]
    fn part_config_load_0x007f5c40_reads_the_clip_rows_as_integers() {
        let data = look_at_row(
            Which::Head as i32,
            [
                ("LookCenterAnimation", 41),
                ("LookupAnimation", 42),
                ("LookDownAnimation", 43),
            ],
            vec![
                ("MinAnimationYaw", -30.0),
                ("MaxAnimationYaw", 30.0),
                ("MinAnimationPitch", -20.0),
                ("MaxAnimationPitch", 20.0),
                ("MinSpeed", 10.0),
                ("MaxSpeed", 50.0),
                ("SlowAngle", 5.0),
                ("FastAngle", 15.0),
                ("MaxAllowedYaw", 25.0),
                ("MaxAllowedPitch", 12.0),
            ],
        );
        let c = PartConfig::load_part_config(&data, Which::Head).expect("the head's row");
        assert_eq!(c.rows, [41, 42, 43]);
        assert_eq!(c.min_yaw, degrees_to_radians(-30.0));
        assert_eq!(c.max_pitch, degrees_to_radians(20.0));
        assert_eq!(c.max_speed, degrees_to_radians(50.0));
        assert_eq!(c.allowed_yaw, degrees_to_radians(25.0));
        assert_eq!(c.allowed_pitch, degrees_to_radians(12.0));
        // The eyes' row is another row: this table has none.
        assert!(PartConfig::load_part_config(&data, Which::Eyes).is_none());
    }

    /// LookAt::PartConfig::Load 0x007F5C40: the range ends and the speeds are each the degrees times the double at 0x00AF14C0
    /// (not pi / 180), rounded to a float once (0x007F5D69 to 0x007F5DE5).
    #[test]
    fn part_config_load_0x007f5c40_turns_degrees_to_radians_by_the_exes_constant() {
        assert_ne!(RADIANS_PER_DEGREE, std::f64::consts::PI / 180.0);
        let row = RawRow {
            min_yaw: -33.0,
            max_yaw: 47.0,
            min_pitch: -21.0,
            max_pitch: 38.0,
            min_speed: 17.0,
            max_speed: 263.0,
            ..plain_row()
        };
        let c = PartConfig::from_row(row);
        let rad = |d: f32| (f64::from(d) * RADIANS_PER_DEGREE) as f32;
        assert_eq!(
            [c.min_yaw, c.max_yaw, c.min_pitch, c.max_pitch, c.min_speed, c.max_speed],
            [rad(-33.0), rad(47.0), rad(-21.0), rad(38.0), rad(17.0), rad(263.0)]
        );
    }

    /// LookAt::PartConfig::Load 0x007F5C40: the slow and fast angles are cos(a / 2): radians stored as a float, halved by the
    /// double 0.5 at 0x00AE70F8 and stored as a float, the cosine (_CIcos 0x008E6020) stored as a float (0x007F5DEB to
    /// 0x007F5E41).
    #[test]
    fn part_config_load_0x007f5c40_keeps_the_cosine_of_half_the_slow_and_fast_angles() {
        let c = PartConfig::from_row(RawRow {
            slow_angle: 17.0,
            fast_angle: 61.0,
            ..plain_row()
        });
        let cos_half = |d: f32| {
            let half = (f64::from(degrees_to_radians(d)) * 0.5) as f32;
            f64::from(half).cos() as f32
        };
        assert_eq!(c.cos_slow, cos_half(17.0));
        assert_eq!(c.cos_fast, cos_half(61.0));
        assert!((c.cos_slow - 8.5f32.to_radians().cos()).abs() < 1e-6);
        assert!(c.cos_slow > c.cos_fast);
    }

    /// LookAt::PartConfig::Load 0x007F5C40: the allowed yaw is min(max(allowed, 0), end), then min(max(that, 0), -start)
    /// (0x007F5E43 to 0x007F5EE3): inside the range it is kept, past the end it is the end, below 0 it is 0, past the start
    /// negated it is that, even where that is below 0.
    #[test]
    fn part_config_load_0x007f5c40_holds_the_allowed_yaw_to_the_yaw_range() {
        let allowed = |max_allowed_yaw: f32, min_yaw: f32, max_yaw: f32| {
            PartConfig::from_row(RawRow {
                min_yaw,
                max_yaw,
                max_allowed_yaw,
                ..plain_row()
            })
            .allowed_yaw
        };
        let rad = degrees_to_radians;
        assert_eq!(allowed(20.0, -45.0, 45.0), rad(20.0));
        assert_eq!(allowed(60.0, -45.0, 45.0), rad(45.0));
        assert_eq!(allowed(-5.0, -45.0, 45.0), 0.0);
        assert_eq!(allowed(20.0, -45.0, -10.0), 0.0);
        assert_eq!(allowed(20.0, -8.0, 45.0), rad(8.0));
        // A range wholly to one side: the start negated is below 0 and is taken.
        assert_eq!(allowed(20.0, 10.0, 45.0), -rad(10.0));
        // The pitch is not touched by the yaw's range.
        let c = PartConfig::from_row(RawRow {
            max_yaw: 5.0,
            ..plain_row()
        });
        assert_eq!(c.allowed_pitch, rad(ALLOWED_PITCH));
    }

    /// LookAt::PartConfig::Load 0x007F5C40: the allowed pitch is held to the pitch range by the same rule (0x007F5EE5 to
    /// 0x007F5F9F).
    #[test]
    fn part_config_load_0x007f5c40_holds_the_allowed_pitch_to_the_pitch_range() {
        let allowed = |max_allowed_pitch: f32, min_pitch: f32, max_pitch: f32| {
            PartConfig::from_row(RawRow {
                min_pitch,
                max_pitch,
                max_allowed_pitch,
                ..plain_row()
            })
            .allowed_pitch
        };
        let rad = degrees_to_radians;
        assert_eq!(allowed(10.0, -45.0, 45.0), rad(10.0));
        assert_eq!(allowed(60.0, -45.0, 30.0), rad(30.0));
        assert_eq!(allowed(-5.0, -45.0, 45.0), 0.0);
        assert_eq!(allowed(10.0, -45.0, -10.0), 0.0);
        assert_eq!(allowed(10.0, -4.0, 45.0), rad(4.0));
        assert_eq!(allowed(10.0, 15.0, 45.0), -rad(15.0));
        // The yaw is not touched by the pitch's range.
        let c = PartConfig::from_row(RawRow {
            max_pitch: 5.0,
            ..plain_row()
        });
        assert_eq!(c.allowed_yaw, rad(ALLOWED_YAW));
    }

    /// Fixture: a look-at table whose rows 0, 1 and 2 each have their own values: clip rows 10r + 1 to 10r + 3 and a max speed of
    /// 100 + r degrees a second.
    fn look_at_table() -> crate::test_support::TableRows {
        (0..3).fold(crate::test_support::TableRows::default(), |t, row| {
            t.int(TABLE_LOOK_AT, "LookCenterAnimation", row, 10 * row + 1)
                .int(TABLE_LOOK_AT, "LookupAnimation", row, 10 * row + 2)
                .int(TABLE_LOOK_AT, "LookDownAnimation", row, 10 * row + 3)
                .float(TABLE_LOOK_AT, "MinAnimationYaw", row, -45.0)
                .float(TABLE_LOOK_AT, "MinAnimationPitch", row, -45.0)
                .float(TABLE_LOOK_AT, "MaxAnimationYaw", row, 45.0)
                .float(TABLE_LOOK_AT, "MaxAnimationPitch", row, 45.0)
                .float(TABLE_LOOK_AT, "MinSpeed", row, 20.0)
                .float(TABLE_LOOK_AT, "MaxSpeed", row, 100.0 + row as f32)
                .float(TABLE_LOOK_AT, "SlowAngle", row, 10.0)
                .float(TABLE_LOOK_AT, "FastAngle", row, 25.0)
                .float(TABLE_LOOK_AT, "MaxAllowedYaw", row, 30.0)
                .float(TABLE_LOOK_AT, "MaxAllowedPitch", row, 15.0)
        })
    }

    /// LookAt::EnsureConfigsLoaded 0x007F62F0: the loop at 0x007F6320 loads row 0, 1 and 2 of table 229 into the eyes', head's
    /// and body's settings, the order GetPartConfig (0x007F6350) indexes them by.
    #[test]
    fn ensure_configs_loaded_0x007f62f0_each_part_takes_its_own_row() {
        let [eyes, head, body] = PartConfig::load_all(&look_at_table()).expect("three rows");
        assert_eq!(eyes.rows, [1, 2, 3]);
        assert_eq!(head.rows, [11, 12, 13]);
        assert_eq!(body.rows, [21, 22, 23]);
        assert_eq!(eyes.max_speed, degrees_to_radians(100.0));
        assert_eq!(head.max_speed, degrees_to_radians(101.0));
        assert_eq!(body.max_speed, degrees_to_radians(102.0));
        for (which, part) in [(Which::Eyes, eyes), (Which::Head, head), (Which::Body, body)] {
            assert_eq!(PartConfig::load_part_config(&look_at_table(), which), Some(part));
        }
    }

    /// LookAt::EnsureConfigsLoaded 0x007F62F0: the settings are loaded once (the byte at 0x00C39098) and every look-at after takes
    /// the same: reading the unchanged table again gives what the first read gave.
    #[test]
    fn ensure_configs_loaded_0x007f62f0_every_look_at_takes_the_same_settings() {
        let first = PartConfig::load_all(&look_at_table()).expect("three rows");
        for _ in 0..3 {
            assert_eq!(PartConfig::load_all(&look_at_table()), Some(first));
        }
        let parts = Parts::new(first, [Some(6.0); 3]);
        let again = Parts::new(
            PartConfig::load_all(&look_at_table()).expect("three rows"),
            [Some(6.0); 3],
        );
        assert_eq!(
            [parts.eyes.config, parts.head.config, parts.body.config],
            [again.eyes.config, again.head.config, again.body.config]
        );
    }

    /// LookAt::GetPartConfig 0x007F6350: part i's settings are row i's (0x00C390E8 + i * 0x34), and LookAt::LookAt (0x006CA690)
    /// hands 0, 1 and 2 to the eyes', head's and body's controllers (+0x10, +0x54, +0x98).
    #[test]
    fn get_part_config_0x007f6350_part_i_takes_row_i() {
        let config = PartConfig::load_all(&look_at_table()).expect("three rows");
        for which in [Which::Eyes, Which::Head, Which::Body] {
            assert_eq!(config[which as usize].rows[0], 10 * which as i32 + 1);
        }
        let parts = Parts::new(config, [Some(6.0); 3]);
        assert_eq!(parts.eyes.config, config[Which::Eyes as usize]);
        assert_eq!(parts.head.config, config[Which::Head as usize]);
        assert_eq!(parts.body.config, config[Which::Body as usize]);
        assert_eq!(parts.head.config.rows, [11, 12, 13]);
    }

    /// LookAt::GetPartConfig 0x007F6350: EnsureConfigsLoaded (0x007F62F0) runs first, so what a controller is given is the
    /// loaded settings, PartConfig::Load's (0x007F5C40) radians and cosines, not the table's degrees.
    #[test]
    fn get_part_config_0x007f6350_answers_the_loaded_settings() {
        let parts = Parts::new(
            PartConfig::load_all(&look_at_table()).expect("three rows"),
            [Some(6.0); 3],
        );
        let body = parts.body.config;
        assert_eq!(body.max_speed, degrees_to_radians(102.0));
        assert_eq!(body.min_yaw, degrees_to_radians(-45.0));
        assert_eq!(body.allowed_yaw, degrees_to_radians(30.0));
        let half = (f64::from(degrees_to_radians(10.0)) * 0.5) as f32;
        assert_eq!(body.cos_slow, f64::from(half).cos() as f32);
    }
    pub(super) const HEAD: usize = 1;

    /// `UpdateLookAtOffset` (0x0070B896-0x0070B8D6): the yaw is the rig's heading (`ToAngle`, atan2(-x, y)) less the facing's.
    #[test]
    fn update_look_at_offset_yaw_is_view_heading_less_facing_heading() {
        // The creature faces +y (0 degrees); the camera looks along -x (90 degrees) and 20 down.
        let view = Vec3::new(-0.9397, 0.0, -0.342);
        let facing = Vec3::new(0.0, 1.0, 0.0);
        let (yaw, _) = controlled_look_offset(Some(view), facing, false, false);
        assert!((yaw - 90.0).abs() < 0.01, "{yaw}");
        // A facing of 30 and a view of 80 give 50, the facing taken off.
        let view = Vec3::new(-0.9848, 0.1736, 0.0);
        let facing = Vec3::new(-0.5, 0.866, 0.0);
        let (yaw, _) = controlled_look_offset(Some(view), facing, false, false);
        assert!((yaw - 50.0).abs() < 0.01, "{yaw}");
        assert_eq!(yaw, view.to_angle() - facing.to_angle());
    }

    /// `UpdateLookAtOffset` (0x0070B846-0x0070B883): the pitch is the rig's elevation (atan2(z, hypot(x, y))) less the facing's.
    #[test]
    fn update_look_at_offset_pitch_is_view_elevation_less_facing_elevation() {
        let view = Vec3::new(-0.9397, 0.0, -0.342);
        let (_, pitch) = controlled_look_offset(Some(view), Vec3::new(0.0, 1.0, 0.0), false, false);
        assert!((pitch + 20.0).abs() < 0.01, "{pitch}");
        // A facing tilted 10 up is taken off: -20 - 10 = -30.
        let facing = Vec3::new(0.0, 0.9848, 0.1736);
        let (_, pitch) = controlled_look_offset(Some(view), facing, false, false);
        assert!((pitch + 30.0).abs() < 0.01, "{pitch}");
        assert_eq!(pitch, view.elevation() - facing.elevation());
    }

    /// `Angle::Wrap` (0x004EDD70) with -180 and 180: a heading of 170 less one of -170 is -20, not 340.
    #[test]
    fn update_look_at_offset_wraps_the_yaw_into_a_half_turn() {
        let (yaw, _) = controlled_look_offset(Some(Vec3::from_angle(170.0)), Vec3::from_angle(-170.0), false, false);
        assert!((yaw + 20.0).abs() < 0.01, "{yaw}");
        let (yaw, _) = controlled_look_offset(Some(Vec3::from_angle(-170.0)), Vec3::from_angle(170.0), false, false);
        assert!((yaw - 20.0).abs() < 0.01, "{yaw}");
        // A camera 10 degrees the other way from the facing gives -10.
        let (yaw, _) = controlled_look_offset(Some(Vec3::from_angle(-10.0)), Vec3::from_angle(0.0), false, false);
        assert!((yaw + 10.0).abs() < 0.01, "{yaw}");
    }

    /// FreeLookMode (input 25) held (0x0070B811): both offsets are 0, whatever the camera.
    #[test]
    fn update_look_at_offset_free_look_gives_none() {
        let facing = Vec3::new(0.0, 1.0, 0.0);
        for view in [
            Vec3::new(-0.9397, 0.0, -0.342),
            Vec3::from_angle(30.0),
            Vec3::new(0.0, 0.9, 0.4),
        ] {
            for above in [false, true] {
                assert_eq!(controlled_look_offset(Some(view), facing, true, above), (0.0, 0.0));
            }
        }
    }

    /// More than 120 degrees of yaw (the double at 0x00AFE6B8, 0x0070B8F0) zeroes both, the pitch too.
    #[test]
    fn update_look_at_offset_past_120_degrees_gives_none() {
        let facing = Vec3::new(0.0, 1.0, 0.0);
        for heading in [121.0, 130.0, 179.0, -121.0, -150.0] {
            let mut view = Vec3::from_angle(heading);
            view.z = -0.3;
            assert_eq!(
                controlled_look_offset(Some(view), facing, false, false),
                (0.0, 0.0),
                "{heading}"
            );
        }
        // Under it the pitch stays.
        let mut view = Vec3::from_angle(119.0);
        view.z = -0.3;
        let (yaw, pitch) = controlled_look_offset(Some(view), facing, false, false);
        assert!((yaw - 119.0).abs() < 0.01 && pitch < -1.0, "{yaw} {pitch}");
    }

    /// A yaw of exactly 120 is kept with its pitch: `TEST AH,0x41` (0x0070B8F8) skips the zeroing on equal.
    #[test]
    fn update_look_at_offset_exactly_120_degrees_is_kept() {
        // Vectors near a heading, x stepped by ulps (`ToAngle` rounds its radians to a float, so not every degree value is
        // reached: a pair whose headings differ by exactly the target is searched for instead).
        let near = |heading: f32, z: f32| {
            let base = Vec3::from_angle(heading);
            (-3000..3000i32).map(move |d| Vec3::new(f32::from_bits(base.x.to_bits().wrapping_add_signed(d)), base.y, z))
        };
        for (target, view_heading, facing_heading) in [(120.0f32, 150.0, 30.0), (-120.0, 30.0, 150.0)] {
            let facings: std::collections::HashMap<u32, Vec3> =
                near(facing_heading, 0.0).map(|f| (f.to_angle().to_bits(), f)).collect();
            let (view, facing) = near(view_heading, -0.3)
                .find_map(|v| {
                    let f = *facings.get(&(v.to_angle() - target).to_bits())?;
                    (v.to_angle() - f.to_angle() == target).then_some((v, f))
                })
                .expect("a pair whose headings differ by exactly the target");
            assert_eq!(view.to_angle() - facing.to_angle(), target);
            let (yaw, pitch) = controlled_look_offset(Some(view), facing, false, false);
            assert_eq!(yaw, target);
            assert!(pitch < -1.0, "{pitch}");
        }
    }

    /// While the camera is above the area's roof cutoff over its focus, the controlled creature's resting look shall keep
    /// its yaw and take no pitch. [UpdateLookAtOffset 0x0070B7D0: the controller's slot 0x38 at 0x0070B91D,
    /// IsCameraAboveRoofCutoff 0x0076F6E0]
    #[test]
    fn a_camera_above_the_roof_cutoff_drops_only_the_looks_pitch() {
        let view = Vec3::new(-0.9397, 0.0, -0.342);
        let facing = Vec3::new(0.0, 1.0, 0.0);
        let (yaw, pitch) = controlled_look_offset(Some(view), facing, false, true);
        assert_eq!(pitch, 0.0);
        assert_eq!(yaw, controlled_look_offset(Some(view), facing, false, false).0);
        assert!((yaw - 90.0).abs() < 0.01, "{yaw}");
    }

    /// `GameModeExplore::UpdateCamera` (0x0070B6C0) with no rig (`this+0x58` null, the JZ at 0x0070B6EE) does not call
    /// `UpdateLookAtOffset`, and with no view that offset is zero, whatever the creature faces or the camera's height.
    #[test]
    fn update_camera_0x0070b6c0_with_no_rig_gives_no_look_offset() {
        for facing in [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.6, -0.8, 0.0),
        ] {
            for above in [false, true] {
                assert_eq!(controlled_look_offset(None, facing, false, above), (0.0, 0.0));
            }
        }
    }

    /// The offset is in degrees and aims only with no target.
    #[test]
    fn the_look_at_offset_is_in_degrees_and_rests_without_a_target() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_look_at_offset(30.0, 10.0);
        let (yaw, pitch) = yaw_pitch(aim.recompute_target_rotation());
        assert!((yaw - 30f32.to_radians()).abs() < 1e-4 && (pitch - 10f32.to_radians()).abs() < 1e-4);
        aim.set_target_position(Some(Vec3::new(0.0, 5.0, 0.0)));
        let ahead = aim.recompute_target_rotation();
        assert!(yaw_pitch(ahead).0.abs() < 0.2, "the target replaces the offset");
    }

    /// `SetLookAtOffset` (0x0069EAC0) passes yaw then pitch on to `SetNeutralOffset` (0x006C9FE0) in the order given, which
    /// makes the neutral of them in degrees with no roll (`FromYawPitchRoll(yaw, pitch, 0)`, 0x006CA003).
    #[test]
    fn set_look_at_offset_0x0069eac0_is_the_yaw_then_the_pitch_in_degrees() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_look_at_offset(40.0, -15.0);
        let neutral = aim.recompute_target_rotation();
        assert_eq!(neutral, Quat::from_yaw_pitch_roll(40.0, -15.0, 0.0));
        assert_ne!(neutral, Quat::from_yaw_pitch_roll(-15.0, 40.0, 0.0), "not swapped");
        let (yaw, pitch) = yaw_pitch(neutral);
        assert!((yaw - 40f32.to_radians()).abs() < 1e-4, "{yaw}");
        assert!((pitch + 15f32.to_radians()).abs() < 1e-4, "{pitch}");
    }

    /// `SetLookAtOffset` (0x0069EAC0) marks the aim to be rebuilt (`SetNeutralOffset` 0x006C9FE0 sets +0x144 at 0x006CA02E), so
    /// an aim already rebuilt takes the new neutral at its next rebuild rather than keeping the old one.
    #[test]
    fn set_look_at_offset_0x0069eac0_marks_the_aim_to_be_rebuilt() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_look_at_offset(10.0, 0.0);
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(10.0, 0.0, 0.0)
        );
        assert!(!aim.is_dirty());
        aim.set_look_at_offset(-20.0, 5.0);
        assert!(aim.is_dirty());
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(-20.0, 5.0, 0.0)
        );
    }

    /// `LookAt::SetNeutralOffset` (0x006C9FE0): the neutral is `FromYawPitchRoll(yaw, pitch, 0)` (0x006CA003) of the arguments in
    /// the order given, in degrees, with no roll.
    #[test]
    fn set_neutral_offset_0x006c9fe0_is_the_yaw_then_the_pitch_in_degrees() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_neutral_offset(30.0, 20.0);
        let neutral = aim.recompute_target_rotation();
        assert_eq!(neutral, Quat::from_yaw_pitch_roll(30.0, 20.0, 0.0));
        assert_ne!(neutral, Quat::from_yaw_pitch_roll(20.0, 30.0, 0.0), "not swapped");
        let (yaw, pitch) = yaw_pitch(neutral);
        assert!((yaw - 30f32.to_radians()).abs() < 1e-4, "{yaw}");
        assert!((pitch - 20f32.to_radians()).abs() < 1e-4, "{pitch}");
    }

    /// `LookAt::SetNeutralOffset` (0x006C9FE0): the aim is marked dirty (+0x144 = 1, 0x006CA02E), so an aim already rebuilt takes
    /// the new neutral at its next rebuild.
    #[test]
    fn set_neutral_offset_0x006c9fe0_marks_the_aim_to_be_rebuilt() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        assert_eq!(aim.recompute_target_rotation(), Quat::IDENTITY);
        assert!(!aim.is_dirty());
        aim.set_neutral_offset(-25.0, 0.0);
        assert!(aim.is_dirty());
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(-25.0, 0.0, 0.0)
        );
    }

    /// `LookAt::SetNeutralOffset` (0x006C9FE0): the neutral is aimed at only by an automatic look-at with no target
    /// (`RecomputeTargetRotation` 0x006CA250): one with a target keeps the target's aim, and a returning one the identity.
    #[test]
    fn set_neutral_offset_0x006c9fe0_does_not_turn_an_aim_at_a_target() {
        let target = Vec3::new(3.0, 4.0, 1.0);
        let mut plain = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        plain.set_target_position(Some(target));
        let mut offset = plain;
        offset.set_neutral_offset(40.0, 10.0);
        assert_eq!(offset.recompute_target_rotation(), plain.recompute_target_rotation());
        let mut returning = Aim {
            mode: Mode::Returning,
            ..Aim::default()
        };
        returning.set_neutral_offset(40.0, 10.0);
        assert_eq!(returning.recompute_target_rotation(), Quat::IDENTITY);
    }

    /// An automatic look-at aimed at `target`, placed with all three parts of `SetEyePlacement` (0x006CA040).
    pub(super) fn placed_at(target: Vec3, eye: Vec3, orientation: Quat, offset: Quat) -> Aim {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some(target));
        aim.set_eye_placement(Some(eye), Some(orientation), Some(offset));
        aim
    }

    /// Fixture: a target off every axis, shared with `look_at_tests`.
    pub(super) const EYE_TARGET: Vec3 = Vec3::new(3.0, 4.0, 1.0);

    /// `SetEyePlacement` (0x006CA040): given eyes are stored (+0xE0, 0x006CA056) and the aim is taken from them; with none
    /// given the eyes held stay.
    #[test]
    fn set_eye_placement_0x006ca040_stores_given_eyes_and_keeps_them_when_none() {
        let orientation = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let offset = Quat::from_yaw_pitch_roll(0.0, 20.0, 0.0);
        let mut moved = placed_at(EYE_TARGET, Vec3::ZERO, orientation, offset);
        moved.set_eye_placement(Some(Vec3::new(1.0, 1.0, 0.0)), None, None);
        let mut want = placed_at(EYE_TARGET, Vec3::new(1.0, 1.0, 0.0), orientation, offset);
        let mut at_origin = placed_at(EYE_TARGET, Vec3::ZERO, orientation, offset);
        let aim = moved.recompute_target_rotation();
        assert_eq!(aim, want.recompute_target_rotation());
        assert_ne!(aim, at_origin.recompute_target_rotation(), "the eyes given are used");
        let mut kept = placed_at(EYE_TARGET, Vec3::new(1.0, 1.0, 0.0), orientation, offset);
        kept.set_eye_placement(None, Some(orientation), Some(offset));
        assert_eq!(
            kept.recompute_target_rotation(),
            aim,
            "no eyes given keeps the eyes held"
        );
    }

    /// `SetEyePlacement` (0x006CA040): a given orientation is stored (+0x100, 0x006CA064 to 0x006CA081); with none given the
    /// orientation held stays.
    #[test]
    fn set_eye_placement_0x006ca040_stores_a_given_orientation_and_keeps_it_when_none() {
        let eye = Vec3::new(1.0, 1.0, 0.0);
        let first = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let second = Quat::from_yaw_pitch_roll(-40.0, 10.0, 0.0);
        let mut turned = placed_at(EYE_TARGET, eye, first, Quat::IDENTITY);
        turned.set_eye_placement(None, Some(second), None);
        let mut want = placed_at(EYE_TARGET, eye, second, Quat::IDENTITY);
        let mut old = placed_at(EYE_TARGET, eye, first, Quat::IDENTITY);
        let aim = turned.recompute_target_rotation();
        assert_eq!(aim, want.recompute_target_rotation());
        assert_ne!(aim, old.recompute_target_rotation(), "the orientation given is used");
        let mut kept = placed_at(EYE_TARGET, eye, second, Quat::IDENTITY);
        kept.set_eye_placement(Some(eye), None, Some(Quat::IDENTITY));
        assert_eq!(
            kept.recompute_target_rotation(),
            aim,
            "no orientation given keeps the one held"
        );
    }

    /// `SetEyePlacement` (0x006CA040): a given eye offset rotation is stored (+0x110, 0x006CA08E to 0x006CA0AB); with none given
    /// the offset held stays.
    #[test]
    fn set_eye_placement_0x006ca040_stores_a_given_offset_and_keeps_it_when_none() {
        let eye = Vec3::new(1.0, 1.0, 0.0);
        let orientation = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let offset = Quat::from_yaw_pitch_roll(0.0, 20.0, 0.0);
        let mut offsetted = placed_at(EYE_TARGET, eye, orientation, Quat::IDENTITY);
        offsetted.set_eye_placement(None, None, Some(offset));
        let mut want = placed_at(EYE_TARGET, eye, orientation, offset);
        let mut plain = placed_at(EYE_TARGET, eye, orientation, Quat::IDENTITY);
        let aim = offsetted.recompute_target_rotation();
        assert_eq!(aim, want.recompute_target_rotation());
        assert_ne!(aim, plain.recompute_target_rotation(), "the offset given is used");
        let mut kept = placed_at(EYE_TARGET, eye, orientation, offset);
        kept.set_eye_placement(Some(eye), Some(orientation), None);
        assert_eq!(
            kept.recompute_target_rotation(),
            aim,
            "no offset given keeps the one held"
        );
    }

    /// `SetEyePlacement` (0x006CA040): the reference (+0xF0) is the orientation times the offset, the orientation the first
    /// operand of `Quaternion::Multiply` (0x004CB640, called at 0x006CA0C4 with +0x100 then +0x110), from the values held after
    /// this call's stores.
    #[test]
    fn set_eye_placement_0x006ca040_reference_is_orientation_times_offset() {
        let eye = Vec3::new(1.0, 1.0, 0.0);
        let orientation = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let offset = Quat::from_yaw_pitch_roll(0.0, 20.0, 0.0);
        let mut both = placed_at(EYE_TARGET, eye, orientation, offset);
        let mut product = placed_at(EYE_TARGET, eye, orientation * offset, Quat::IDENTITY);
        let mut swapped = placed_at(EYE_TARGET, eye, offset * orientation, Quat::IDENTITY);
        let aim = both.recompute_target_rotation();
        assert_eq!(aim, product.recompute_target_rotation());
        assert_ne!(
            aim,
            swapped.recompute_target_rotation(),
            "the orientation is the left operand"
        );
        // Only the offset given: the product takes the orientation held.
        let mut partial = placed_at(EYE_TARGET, eye, orientation, Quat::IDENTITY);
        partial.set_eye_placement(None, None, Some(offset));
        assert_eq!(partial.recompute_target_rotation(), aim);
    }

    /// `SetEyePlacement` (0x006CA040): with nothing given the reference is still recomputed from the parts held (0x006CA0B1 to
    /// 0x006CA0E9 run unconditionally), so the aim is unchanged, and it is marked to be rebuilt.
    #[test]
    fn set_eye_placement_0x006ca040_with_nothing_given_keeps_the_placement() {
        let orientation = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let offset = Quat::from_yaw_pitch_roll(0.0, 20.0, 0.0);
        let mut aim = placed_at(EYE_TARGET, Vec3::new(1.0, 1.0, 0.0), orientation, offset);
        let before = aim.recompute_target_rotation();
        assert!(!aim.is_dirty());
        aim.set_eye_placement(None, None, None);
        assert!(aim.is_dirty());
        assert_eq!(aim.recompute_target_rotation(), before);
    }

    /// `SetEyePlacement` (0x006CA040): every call marks the aim to be rebuilt (+0x144 = 1, 0x006CA0EF), so an aim already rebuilt
    /// takes the new placement at its next rebuild.
    #[test]
    fn set_eye_placement_0x006ca040_marks_the_aim_to_be_rebuilt() {
        let mut aim = placed_at(EYE_TARGET, Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
        let old = aim.recompute_target_rotation();
        assert!(!aim.is_dirty());
        let orientation = Quat::from_yaw_pitch_roll(-40.0, 10.0, 0.0);
        aim.set_eye_placement(None, Some(orientation), None);
        assert!(aim.is_dirty());
        let new = aim.recompute_target_rotation();
        assert_ne!(new, old);
        let mut want = placed_at(EYE_TARGET, Vec3::ZERO, orientation, Quat::IDENTITY);
        assert_eq!(new, want.recompute_target_rotation());
        aim.set_eye_placement(Some(Vec3::ZERO), None, None);
        assert!(aim.is_dirty(), "an unchanged placement still marks it");
    }

    /// `ClearEyeOffsetRotation` (0x006CA130): the offset becomes `UnitW` (0x004CC020, no turn) whatever offset was held.
    #[test]
    fn clear_eye_offset_rotation_0x006ca130_puts_the_offset_to_no_turn() {
        let eye = Vec3::new(1.0, 1.0, 0.0);
        let orientation = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let mut want = placed_at(EYE_TARGET, eye, orientation, Quat::IDENTITY);
        let want = want.recompute_target_rotation();
        for held in [
            Quat::IDENTITY,
            Quat::from_yaw_pitch_roll(0.0, 20.0, 0.0),
            Quat::from_yaw_pitch_roll(-60.0, 5.0, 0.0),
        ] {
            let mut aim = placed_at(EYE_TARGET, eye, orientation, held);
            aim.clear_eye_offset_rotation();
            assert_eq!(aim.recompute_target_rotation(), want, "held {held:?}");
        }
    }

    /// `ClearEyeOffsetRotation` (0x006CA130) passes null eyes and orientation (0x006CA139, 0x006CA13B): both stay as held.
    #[test]
    fn clear_eye_offset_rotation_0x006ca130_keeps_eyes_and_orientation() {
        let offset = Quat::from_yaw_pitch_roll(0.0, 20.0, 0.0);
        let orientation = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let mut aim = placed_at(EYE_TARGET, Vec3::new(1.0, 1.0, 0.0), orientation, offset);
        aim.clear_eye_offset_rotation();
        let mut want = placed_at(EYE_TARGET, Vec3::new(1.0, 1.0, 0.0), orientation, Quat::IDENTITY);
        let mut at_origin = placed_at(EYE_TARGET, Vec3::ZERO, orientation, Quat::IDENTITY);
        let mut unturned = placed_at(EYE_TARGET, Vec3::new(1.0, 1.0, 0.0), Quat::IDENTITY, Quat::IDENTITY);
        let cleared = aim.recompute_target_rotation();
        assert_eq!(cleared, want.recompute_target_rotation());
        assert_ne!(cleared, at_origin.recompute_target_rotation(), "the eyes are kept");
        assert_ne!(cleared, unturned.recompute_target_rotation(), "the orientation is kept");
    }

    /// `ClearEyeOffsetRotation` (0x006CA130): through `SetEyePlacement` the reference becomes the orientation alone and the aim is
    /// marked to be rebuilt (0x006CA0EF), so an aim already rebuilt drops the offset at its next rebuild.
    #[test]
    fn clear_eye_offset_rotation_0x006ca130_rebuilds_the_aim_from_the_orientation() {
        let orientation = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let mut aim = placed_at(
            EYE_TARGET,
            Vec3::ZERO,
            orientation,
            Quat::from_yaw_pitch_roll(0.0, 20.0, 0.0),
        );
        let offset_aim = aim.recompute_target_rotation();
        assert!(!aim.is_dirty());
        aim.clear_eye_offset_rotation();
        assert!(aim.is_dirty());
        let cleared = aim.recompute_target_rotation();
        assert_ne!(cleared, offset_aim);
        let mut want = placed_at(EYE_TARGET, Vec3::ZERO, orientation, Quat::IDENTITY);
        assert_eq!(cleared, want.recompute_target_rotation());
    }

    /// `LookAt::Update` (0x006CAD80) passes no offset to `SetEyePlacement` when the offset is kept (+0x16D), so the cleared
    /// offset a line's speaker holds stays while the eyes and orientation follow the model.
    #[test]
    fn set_eye_placement_0x006ca040_a_kept_offset_is_not_replaced_by_the_model() {
        let eye = Vec3::new(1.0, 1.0, 0.0);
        let orientation = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let model_offset = Quat::from_yaw_pitch_roll(0.0, 20.0, 0.0);
        let mut aim = placed_at(EYE_TARGET, Vec3::ZERO, Quat::IDENTITY, model_offset);
        aim.hold_clear_offset();
        aim.place(eye, orientation, model_offset);
        let mut want = placed_at(EYE_TARGET, eye, orientation, Quat::IDENTITY);
        assert_eq!(aim.recompute_target_rotation(), want.recompute_target_rotation());
        aim.release_offset();
        aim.place(eye, orientation, model_offset);
        let mut taken = placed_at(EYE_TARGET, eye, orientation, model_offset);
        assert_eq!(aim.recompute_target_rotation(), taken.recompute_target_rotation());
    }

    /// `SetTargetPosition` (0x006CA100): a target given is held (+0x130 = 1, +0x120) and an automatic look-at aims toward it from
    /// the eyes (`RecomputeTargetRotation` 0x006CA250); a second target replaces the first.
    #[test]
    fn set_target_position_0x006ca100_aims_at_the_place_given() {
        let mut aim = placed_at(Vec3::new(-2.0, 5.0, 0.0), Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
        assert!(aim.is_aimed());
        let first = aim.recompute_target_rotation();
        aim.set_target_position(Some(EYE_TARGET));
        assert!(aim.is_aimed());
        let mut want = placed_at(EYE_TARGET, Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
        let second = aim.recompute_target_rotation();
        assert_eq!(second, want.recompute_target_rotation());
        assert_ne!(second, first, "the new place replaces the old");
        assert_ne!(second, Quat::IDENTITY, "aimed at the place, not the neutral");
    }

    /// `SetTargetPosition` (0x006CA100) with no target (+0x130 = 0): the look-at is no longer aimed and an automatic one aims at its
    /// neutral (`RecomputeTargetRotation` 0x006CA250 takes +0x134).
    #[test]
    fn set_target_position_0x006ca100_with_none_aims_at_the_neutral() {
        let mut aim = placed_at(EYE_TARGET, Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
        aim.set_neutral_offset(15.0, -5.0);
        let aimed = aim.recompute_target_rotation();
        assert_ne!(aimed, Quat::from_yaw_pitch_roll(15.0, -5.0, 0.0));
        aim.set_target_position(None);
        assert!(!aim.is_aimed());
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(15.0, -5.0, 0.0)
        );
    }

    /// `SetTargetPosition` (0x006CA100): every call marks the aim to be rebuilt (+0x144 = 1, 0x006CA120), with a target or without,
    /// so an aim already rebuilt takes the new target, or its loss, at the next rebuild.
    #[test]
    fn set_target_position_0x006ca100_marks_the_aim_to_be_rebuilt() {
        let mut aim = placed_at(EYE_TARGET, Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
        aim.recompute_target_rotation();
        assert!(!aim.is_dirty());
        aim.set_target_position(None);
        assert!(aim.is_dirty());
        assert_eq!(aim.recompute_target_rotation(), Quat::IDENTITY, "the default neutral");
        assert!(!aim.is_dirty());
        aim.set_target_position(None);
        assert!(aim.is_dirty(), "a call that changes nothing still marks it");
        aim.recompute_target_rotation();
        aim.set_target_position(Some(EYE_TARGET));
        assert!(aim.is_dirty());
        assert_ne!(aim.recompute_target_rotation(), Quat::IDENTITY);
    }

    /// The hover: a delay of 250 to 500 ms on a new object, the look given once when it ends, a stealthed object and the ground
    /// clear it, and the cursor leaving with nothing given clears nothing.
    #[test]
    fn the_cursor_looks_after_its_delay_once() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut hover = CursorHover::default();
        assert_eq!(hover.clear_cursor_look_target(), None);
        assert_eq!(hover.update(0.016, Some((7, false)), &globals, &mut rng), None);
        assert!((250..500).contains(&hover.countdown), "{}", hover.countdown);
        let mut given = Vec::new();
        for _ in 0..40 {
            given.extend(hover.update(0.016, Some((7, false)), &globals, &mut rng));
        }
        assert_eq!(given, vec![Slot2::Set(7)]);
        assert_eq!(hover.update(0.016, None, &globals, &mut rng), Some(Slot2::Clear));
        assert_eq!(hover.update(0.016, None, &globals, &mut rng), None);
        // A stealthed object is remembered and clears at once.
        assert_eq!(
            hover.update(0.016, Some((9, true)), &globals, &mut rng),
            Some(Slot2::Clear)
        );
        assert_eq!(hover.update(0.016, None, &globals, &mut rng), None);
    }

    /// A hover remembering object 7, its look already given.
    fn hover_looking_at_7() -> CursorHover {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut hover = CursorHover::default();
        hover.update(0.016, Some((7, false)), &globals, &mut rng);
        for _ in 0..40 {
            hover.update(0.016, Some((7, false)), &globals, &mut rng);
        }
        hover
    }

    /// 0x0070BF2C: the remembered object goes to -1, so a second call finds nothing, and the same object hovered again is a new
    /// one with a fresh delay rather than a look at once.
    #[test]
    fn clear_cursor_look_target_0x0070bf00_forgets_the_remembered_object() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut hover = hover_looking_at_7();
        assert_eq!(hover.clear_cursor_look_target(), Some(Slot2::Clear));
        assert_eq!(hover.hovered, None);
        assert_eq!(hover.clear_cursor_look_target(), None);
        assert_eq!(hover.update(0.016, Some((7, false)), &globals, &mut rng), None);
        assert!((250..500).contains(&hover.countdown), "{}", hover.countdown);
    }

    /// 0x0070BF80: with an object remembered, slot 2 is cleared (`SetLookAtTarget(-1, 2)`), whether the look was given or the
    /// delay is still running.
    #[test]
    fn clear_cursor_look_target_0x0070bf00_clears_slot_2_when_an_object_is_remembered() {
        let mut given = hover_looking_at_7();
        assert_eq!(given.clear_cursor_look_target(), Some(Slot2::Clear));
        let mut waiting = CursorHover::default();
        waiting.update(0.016, Some((9, false)), &Globals::shipped(), &mut Randoms::default());
        assert_eq!(waiting.clear_cursor_look_target(), Some(Slot2::Clear));
    }

    /// 0x0070BF64: the cursor is set to "standard" exactly when the clear happens, which the caller reads from the clear being
    /// returned (the app's `ResetCursor`): once for a remembered object, not again for the same call repeated.
    #[test]
    fn clear_cursor_look_target_0x0070bf00_reports_the_clear_that_resets_the_cursor() {
        let mut hover = hover_looking_at_7();
        let resets = (0..3).filter(|_| hover.clear_cursor_look_target().is_some()).count();
        assert_eq!(resets, 1);
    }

    /// 0x0070BF2A: with nothing remembered, nothing happens: no clear of slot 2 (a `SelectTarget` look stays) and no cursor set.
    #[test]
    fn clear_cursor_look_target_0x0070bf00_with_nothing_remembered_does_nothing() {
        let mut hover = CursorHover::default();
        assert_eq!(hover.clear_cursor_look_target(), None);
        assert_eq!(hover, CursorHover::default());
    }

    /// `UpdateCursorShape` 0x0070F600 at 0x0070FE4F-0x0070FE74: the same object counts its countdown down by the frame's
    /// seconds times 1000, truncated, held at 0, and gives no look on that frame.
    #[test]
    fn update_cursor_shape_0x0070f600_counts_the_hover_down_by_truncated_ms() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut hover = CursorHover {
            hovered: Some(7),
            countdown: 100,
        };
        assert_eq!(hover.update(0.0509, Some((7, false)), &globals, &mut rng), None);
        assert_eq!(hover.countdown, 50);
        assert_eq!(hover.update(1.0, Some((7, false)), &globals, &mut rng), None);
        assert_eq!(hover.countdown, 0);
        assert_eq!(rng, Randoms::default(), "the countdown draws nothing");
    }

    /// 0x0070FE7F-0x0070FE9E: a countdown of 0 gives `SetLookAtTarget(object, 2)` and goes to -1, after which the same
    /// object does nothing more.
    #[test]
    fn update_cursor_shape_0x0070f600_gives_the_look_at_zero_once() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut hover = CursorHover {
            hovered: Some(7),
            countdown: 0,
        };
        assert_eq!(
            hover.update(0.016, Some((7, false)), &globals, &mut rng),
            Some(Slot2::Set(7))
        );
        assert_eq!(hover.countdown, -1);
        for _ in 0..3 {
            assert_eq!(hover.update(0.016, Some((7, false)), &globals, &mut rng), None);
            assert_eq!(hover.countdown, -1);
        }
    }

    /// 0x0070FEA9-0x0070FF7C: a new object is remembered with a countdown of `RandomBelow(max - min) + min`, the globals
    /// rows 8 and 7 each truncated to an int, drawn from the shared stream.
    #[test]
    fn update_cursor_shape_0x0070f600_draws_a_new_objects_delay_from_the_truncated_globals() {
        let globals = Globals {
            hover_delay: (100.7, 300.9),
            ..Globals::shipped()
        };
        let mut rng = Randoms::default();
        let mut expected = rng;
        let delay = expected.random_below(200) as i32 + 100;
        let mut hover = CursorHover {
            hovered: Some(7),
            countdown: -1,
        };
        assert_eq!(hover.update(0.016, Some((9, false)), &globals, &mut rng), None);
        assert_eq!(hover.hovered, Some(9));
        assert_eq!(hover.countdown, delay);
        assert_eq!(rng, expected);
    }

    /// 0x0070FEB8-0x0070FEC7: a new object whose stealth word (+0x7F0) is set calls `ClearCursorLookTarget` and draws no delay.
    #[test]
    fn update_cursor_shape_0x0070f600_clears_the_look_for_a_stealthed_new_object() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut hover = CursorHover::default();
        assert_eq!(
            hover.update(0.016, Some((9, true)), &globals, &mut rng),
            Some(Slot2::Clear)
        );
        assert_eq!(hover.hovered, None);
        assert_eq!(rng, Randoms::default());
    }

    fn parts(has_clips: [bool; 3]) -> Parts {
        Parts::new(PartConfig::shipped(), has_clips.map(|h| h.then_some(6.0)))
    }

    /// `ActionHeadtracking::Update` (0x007D0D00): each look step is one `LookAt::Apply` of its length (CALL 0x007D0E9A), one
    /// after another; with no step there is no `Apply` and nothing turns.
    #[test]
    fn action_headtracking_0x007d0d00_applies_each_step_in_turn_and_none_without_one() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some(Vec3::new(3.0, 4.0, 1.0)));
        let (mut by_hand, mut hand_parts) = (aim, parts([true; 3]));
        for dt in [0.25, 0.25] {
            let rotation = by_hand.recompute_target_rotation();
            let rest = hand_parts.apply(rotation, dt);
            by_hand.finish_apply(rest);
        }
        let mut stepped = parts([true; 3]);
        aim.apply_steps(&mut stepped, &[0.25, 0.25]);
        assert_eq!(stepped, hand_parts);
        assert_ne!(stepped, parts([true; 3]), "the steps turned it");
        let before = (aim, stepped);
        aim.apply_steps(&mut stepped, &[]);
        assert_eq!((aim, stepped), before, "no step, no turn");
    }

    /// `LookAt::Apply` does nothing for a look-at that is off (mode 0, the test at 0x006CA996): the steps
    /// `ActionHeadtracking::Update` (0x007D0D00) hands one turn nothing, and a returning look-at that a step ends in off takes
    /// none of the steps after it.
    #[test]
    fn action_headtracking_0x007d0d00_steps_of_a_look_at_that_is_off_turn_nothing() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some(Vec3::new(3.0, 4.0, 1.0)));
        let mut turned = parts([true; 3]);
        aim.apply_steps(&mut turned, &[0.25]);
        aim.mode = Mode::Off;
        let before = (aim, turned);
        aim.apply_steps(&mut turned, &[0.25, 0.25]);
        assert_eq!((aim, turned), before);
        // Returning at neutral: the first step ends it in off (0x006CAA59), the second does nothing.
        let mut returning = Aim {
            mode: Mode::Returning,
            ..Aim::default()
        };
        let (mut one, mut one_parts) = (returning, parts([true; 3]));
        one.apply_steps(&mut one_parts, &[0.25]);
        assert_eq!(one.mode, Mode::Off);
        let mut two_parts = parts([true; 3]);
        returning.apply_steps(&mut two_parts, &[0.25, 0.25]);
        assert_eq!((returning, two_parts), (one, one_parts));
    }

    /// `ActionHeadtracking::Update` (0x007D0D00) on its first update with no target: `SetNeutralOffset(0, 0)` (CALL 0x007D0D6D)
    /// and `SetTargetPosition(0, 0)` (CALL 0x007D0D76) leave a look-at that had an offset and a target aimed at the neutral
    /// itself, with no target.
    #[test]
    fn action_headtracking_0x007d0d00_no_target_clears_the_neutral_offset_and_the_target() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_neutral_offset(30.0, 10.0);
        aim.set_target_position(Some(Vec3::new(3.0, 4.0, 1.0)));
        aim.set_neutral_offset(0.0, 0.0);
        aim.set_target_position(None);
        assert!(!aim.is_aimed());
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(0.0, 0.0, 0.0)
        );
    }

    /// `ActionHeadtracking::Update` (0x007D0D00) aims the look-at each update: with a target at the place alone of the target
    /// actor's placement (`GetModelPlacement` CALL 0x007D0E13, `SetTargetPosition(1, pos)` CALL 0x007D0E27), with none at no
    /// target (the two zeroes pushed at 0x007D0E21), so toward the neutral.
    #[test]
    fn action_headtracking_0x007d0d00_aims_at_the_targets_place_or_at_none() {
        let place = Vec3::new(3.0, 4.0, 1.0);
        let eyes = get_model_placement(None, None, place, Quat::from_yaw_pitch_roll(50.0, 0.0, 0.0)).position;
        assert_eq!(eyes, place);
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        let neutral = aim.recompute_target_rotation();
        aim.set_target_position(Some(eyes));
        assert!(aim.is_aimed());
        assert_ne!(aim.recompute_target_rotation(), neutral, "turned to the target");
        aim.set_target_position(None);
        assert!(!aim.is_aimed());
        assert_eq!(aim.recompute_target_rotation(), neutral);
    }

    fn angle_of(q: Quat) -> f32 {
        2.0 * q.w.abs().clamp(0.0, 1.0).acos()
    }

    fn run(p: &mut Parts, target: (f32, f32), seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            p.apply(turn_of(target), 1.0 / 60.0);
        }
    }

    /// The table's rows come out as `PartConfig::Load` leaves them: radians, the slow and fast angles as cosines of half, and the most
    /// allowed held to the clips' range (a row allowing more than the range covers is cut to it, a negative one to 0).
    #[test]
    fn a_row_is_loaded_in_radians_and_held_to_the_range() {
        let [eyes, head, body] = PartConfig::shipped();
        assert!((eyes.allowed_yaw - 20f32.to_radians()).abs() < 1e-5);
        assert!((eyes.allowed_pitch - 10f32.to_radians()).abs() < 1e-5);
        assert!((head.allowed_yaw - 45f32.to_radians()).abs() < 1e-5);
        assert!((body.allowed_pitch - 30f32.to_radians()).abs() < 1e-5);
        assert!((head.cos_slow - (10f32.to_radians()).cos()).abs() < 1e-5);
        assert!((head.cos_fast - (27.5f32.to_radians()).cos()).abs() < 1e-5);
        assert!((head.max_speed - 200f32.to_radians()).abs() < 1e-4);
        let wide = |yaw, pitch| {
            PartConfig::from_row(RawRow {
                rows: [0; 3],
                min_yaw: -30.0,
                max_yaw: 45.0,
                min_pitch: -45.0,
                max_pitch: 45.0,
                min_speed: 1.0,
                max_speed: 1.0,
                slow_angle: 10.0,
                fast_angle: 20.0,
                max_allowed_yaw: yaw,
                max_allowed_pitch: pitch,
            })
        };
        let c = wide(90.0, -5.0);
        assert!(
            (c.allowed_yaw - 30f32.to_radians()).abs() < 1e-5,
            "the range's start, negated"
        );
        assert_eq!(c.allowed_pitch, 0.0);
    }

    /// A turn about the vertical takes the yaw limit, one about a horizontal axis the pitch limit, a slanted one the blend.
    #[test]
    fn the_limit_blends_by_the_axis() {
        let head = PartConfig::shipped()[HEAD];
        let (yaw, pitch) = (head.allowed_yaw, head.allowed_pitch);
        let vertical = angle_of(limit_target(turn_of((1.5, 0.0)), &head));
        assert!((vertical - yaw).abs() < 1e-3, "vertical: {vertical}");
        let horizontal = angle_of(limit_target(turn_of((0.0, 1.0)), &head));
        assert!((horizontal - pitch).abs() < 1e-3, "horizontal: {horizontal}");
        let slanted = angle_of(limit_target(turn_of((1.0, 1.0)), &head));
        assert!(slanted > pitch + 1e-3 && slanted < yaw - 1e-3, "slanted: {slanted}");
        // Inside the limit nothing changes.
        let inside = turn_of((0.1, 0.05));
        assert_eq!(limit_target(inside, &head), inside);
    }

    /// The head's speed is its slow speed for a small turn and its fast one for a big one, and it never goes under what it has
    /// reached while a turn lasts; the eyes are flat at 360 degrees a second.
    #[test]
    fn a_part_turns_at_a_speed_from_the_angle_left() {
        let mut head = Controller::new(PartConfig::shipped()[HEAD], Some(6.0));
        head.update(0.1, turn_of((5f32.to_radians(), 0.0)));
        let (yaw, _) = head.angles();
        assert!(
            (yaw - 2f32.to_radians()).abs() < 1e-3,
            "slow: {} degrees in 0.1 s",
            yaw.to_degrees()
        );
        let mut head = Controller::new(PartConfig::shipped()[HEAD], Some(6.0));
        head.update(0.05, turn_of((40f32.to_radians(), 0.0)));
        let (yaw, _) = head.angles();
        assert!(yaw.to_degrees() > 4.0, "fast: {} degrees in 0.05 s", yaw.to_degrees());
        // The multiplier scales it.
        let mut slow = Controller::new(PartConfig::shipped()[HEAD], Some(6.0));
        slow.set_turn_speed_multiplier(0.5);
        slow.update(0.05, turn_of((40f32.to_radians(), 0.0)));
        assert!(slow.angles().0 < yaw);
    }

    /// Fixture: a part's settings with a range and limits of 90 degrees every way, the given speeds in degrees a second, a slow
    /// angle of 10 degrees and a fast one of 25.
    fn speed_config(min_speed: f32, max_speed: f32) -> PartConfig {
        PartConfig::from_row(RawRow {
            rows: [1, 2, 3],
            min_yaw: -90.0,
            max_yaw: 90.0,
            min_pitch: -90.0,
            max_pitch: 90.0,
            min_speed,
            max_speed,
            slow_angle: 10.0,
            fast_angle: 25.0,
            max_allowed_yaw: 90.0,
            max_allowed_pitch: 90.0,
        })
    }

    /// The yaw a controller is at, in degrees.
    pub(super) fn yaw_degrees(c: &Controller) -> f32 {
        c.angles().0.to_degrees()
    }

    /// `LookAt::SetTurnSpeedMultiplier` (0x006C9F10): each of the three controllers takes its own settings' MinSpeed and MaxSpeed
    /// (settings +0x24, +0x28) times the multiplier (0x006C9F1A, 0x006C9F3B, 0x006C9F5E): the eyes, the head and the body,
    /// flat at 10, 20 and 30 degrees a second, turn 10, 20 and 30 degrees in half a second at a multiplier of 2. A part whose
    /// speeds differ has both scaled: its slow speed for a small turn, its fast one for a big one.
    #[test]
    fn set_turn_speed_multiplier_0x006c9f10_scales_each_parts_own_speeds() {
        let mut p = Parts::new(
            [
                speed_config(10.0, 10.0),
                speed_config(20.0, 20.0),
                speed_config(30.0, 30.0),
            ],
            [Some(6.0); 3],
        );
        p.set_turn_speed_multiplier(2.0);
        let target = turn_of((60f32.to_radians(), 0.0));
        for (c, turned) in [(&mut p.eyes, 10.0), (&mut p.head, 20.0), (&mut p.body, 30.0)] {
            c.update(0.5, target);
            assert!(
                (yaw_degrees(c) - turned).abs() < 1e-2,
                "{} for {turned}",
                yaw_degrees(c)
            );
        }
        // Slow 10, fast 40: a 2 degree turn (inside the slow angle) goes at the slow speed, a 60 degree one (past the fast angle) at
        // the fast speed, both doubled.
        let mut small = Controller::new(speed_config(10.0, 40.0), Some(6.0));
        small.set_turn_speed_multiplier(2.0);
        small.update(0.01, turn_of((2f32.to_radians(), 0.0)));
        assert!(
            (yaw_degrees(&small) - 0.2).abs() < 5e-3,
            "slow: {}",
            yaw_degrees(&small)
        );
        let mut big = Controller::new(speed_config(10.0, 40.0), Some(6.0));
        big.set_turn_speed_multiplier(2.0);
        big.update(0.25, target);
        assert!((yaw_degrees(&big) - 20.0).abs() < 1e-2, "fast: {}", yaw_degrees(&big));
    }

    /// `LookAt::SetTurnSpeedMultiplier` (0x006C9F10): the speeds are the settings' (read from [controller + 4] each call) times
    /// the multiplier, so a second call replaces the first: 2 then 3 turns a 10 degree a second part 30 degrees in a second, not 60.
    #[test]
    fn set_turn_speed_multiplier_0x006c9f10_does_not_compound() {
        let mut c = Controller::new(speed_config(10.0, 10.0), Some(6.0));
        c.set_turn_speed_multiplier(2.0);
        c.set_turn_speed_multiplier(3.0);
        c.update(1.0, turn_of((60f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&c) - 30.0).abs() < 1e-2, "{}", yaw_degrees(&c));
    }

    /// `LookAt::SetTurnSpeedMultiplier` (0x006C9F10): each part's turn speed goes back to -1.0 (0x006C9F30, 0x006C9F4D,
    /// 0x006C9F72), so the next update takes the speed its angle gives even below what the turn had reached: a part that reached
    /// its fast 40 degrees a second goes on at its slow 10 for a small turn after the call, and at 40 without it.
    #[test]
    fn set_turn_speed_multiplier_0x006c9f10_forgets_the_turn_in_hand() {
        let started = || {
            let mut c = Controller::new(speed_config(10.0, 40.0), Some(6.0));
            c.update(0.25, turn_of((60f32.to_radians(), 0.0)));
            assert!((yaw_degrees(&c) - 10.0).abs() < 1e-2, "{}", yaw_degrees(&c));
            c
        };
        let near = turn_of((12f32.to_radians(), 0.0));
        let mut reset = started();
        reset.set_turn_speed_multiplier(1.0);
        reset.update(0.01, near);
        let mut kept = started();
        kept.update(0.01, near);
        let start = yaw_degrees(&started());
        assert!(
            (yaw_degrees(&reset) - start - 0.1).abs() < 5e-3,
            "reset: {}",
            yaw_degrees(&reset) - start
        );
        assert!(
            (yaw_degrees(&kept) - start - 0.4).abs() < 5e-3,
            "kept: {}",
            yaw_degrees(&kept) - start
        );
    }

    /// The body turns first, takes what its limits allow (45 degrees of yaw), and hands the rest to the head, which hands what it
    /// cannot take to the eyes: the three add up to the target.
    #[test]
    fn each_part_is_handed_what_the_one_before_left() {
        let mut p = parts([true; 3]);
        p.switches.primary[2] = true;
        run(&mut p, (80f32.to_radians(), 0.0), 4.0);
        let (body, head, eyes) = (p.body.angles().0, p.head.angles().0, p.eyes.angles().0);
        assert!((body - 45f32.to_radians()).abs() < 2e-3, "body {}", body.to_degrees());
        assert!((head - 35f32.to_radians()).abs() < 2e-3, "head {}", head.to_degrees());
        assert!(eyes.abs() < 2e-3, "eyes {}", eyes.to_degrees());
        // With the body off (its usual state) the head takes 45 and the eyes the other 20 they may.
        let mut p = parts([true; 3]);
        run(&mut p, (80f32.to_radians(), 0.0), 4.0);
        assert!(p.body.angles().0.abs() < 1e-4);
        assert!((p.head.angles().0 - 45f32.to_radians()).abs() < 2e-3);
        assert!((p.eyes.angles().0 - 20f32.to_radians()).abs() < 2e-3);
        // No target: all come home.
        run(&mut p, (0.0, 0.0), 4.0);
        assert!(p.head.angles().0.abs() < 1e-3 && p.eyes.angles().0.abs() < 1e-3);
    }

    /// A part without its clips stays at neutral and hands the whole target on; one switched off (the eyes and head in combat) goes
    /// home, the next part getting what is left.
    #[test]
    fn a_part_without_clips_or_switched_off_hands_the_target_on() {
        let mut p = parts([true, false, true]);
        run(&mut p, (30f32.to_radians(), 0.0), 2.0);
        assert!(p.head.angles().0.abs() < 1e-6);
        assert!(
            (p.eyes.angles().0 - 20f32.to_radians()).abs() < 2e-3,
            "the eyes take what they may of the whole"
        );
        let mut p = parts([true; 3]);
        run(&mut p, (30f32.to_radians(), 0.0), 2.0);
        assert!(p.head.angles().0 > 0.4);
        p.switches.set_parts_for_combat(true);
        run(&mut p, (30f32.to_radians(), 0.0), 3.0);
        // Home, as near as the exe takes it: a part within |w| 0.9999 (1.6 degrees) of neutral is left (0x006CA1C3).
        assert!(p.head.angles().0.abs() < 0.03 && p.eyes.angles().0.abs() < 0.03);
        // A loaded shot uses the alternate set: the body on, the eyes and head off.
        p.switches.alternate = [false, false, true];
        p.switches.loaded = true;
        run(&mut p, (30f32.to_radians(), 0.0), 3.0);
        assert!((p.body.angles().0 - 30f32.to_radians()).abs() < 2e-3);
        assert!(p.head.angles().0.abs() < 0.03);
    }

    /// Fixture for `ApplyPart` (0x006CA150): a controller of 10 degrees a second with room every way, snapped to `at` (a step of 100
    /// degrees passes the right angle).
    fn controller_at(at: Quat) -> Controller {
        let mut c = Controller::new(speed_config(10.0, 10.0), Some(6.0));
        c.update(10.0, at);
        c
    }

    /// Fixture for `ApplyPart` (0x006CA150): three parts with the eyes and the head off and at neutral (so `Apply` passes them by
    /// and hands the target on whole), and the body, switched `on` or off, at `at`.
    fn body_alone(on: bool, at: Quat) -> Parts {
        let mut p = Parts::new([speed_config(10.0, 10.0); 3], [Some(6.0); 3]);
        p.switches.primary = [false, false, on];
        p.body = controller_at(at);
        p
    }

    /// `ApplyPart` (0x006CA150): a part that is on is updated toward the target it is handed (`PartLookAtController::Update`
    /// 0x007F53E0 at 0x006CA192 with the dt): 1 degree in 0.1 s at 10 degrees a second, as the controller alone turns.
    #[test]
    fn apply_part_0x006ca150_turns_a_part_that_is_on_toward_its_target() {
        let target = turn_of((30f32.to_radians(), 0.0));
        let mut p = body_alone(true, Quat::IDENTITY);
        p.apply(target, 0.1);
        let mut alone = controller_at(Quat::IDENTITY);
        alone.update(0.1, target);
        assert_eq!(p.body.current(), alone.current());
        assert!((yaw_degrees(&p.body) - 1.0).abs() < 1e-2, "{}", yaw_degrees(&p.body));
    }

    /// `ApplyPart` (0x006CA150): after the update the target is replaced by the target times the conjugate of where the part now
    /// is (`Quaternion::Multiply` 0x004CB640 at 0x006CA220, the target first), not of where it was.
    #[test]
    fn apply_part_0x006ca150_hands_on_the_target_times_the_conjugate_of_the_part() {
        let target = turn_of((30f32.to_radians(), 10f32.to_radians()));
        let start = turn_of((5f32.to_radians(), 0.0));
        let mut p = body_alone(true, start);
        let rest = p.apply(target, 0.1);
        let now = p.body.current();
        assert_ne!(now, start);
        assert_eq!(rest, target * now.conjugate());
        assert_ne!(rest, target * start.conjugate(), "where the part is after the update");
        assert_ne!(rest, now.conjugate() * target, "the target on the left");
    }

    /// `ApplyPart` (0x006CA150): a part that is off with |w| at least 0.9999 ([`AT_NEUTRAL_W`], 0x006CA1C3) is left as it is, and
    /// the target goes on unchanged.
    #[test]
    fn apply_part_0x006ca150_leaves_a_part_that_is_off_at_neutral() {
        let near = turn_of((1f32.to_radians(), 0.0));
        let target = turn_of((30f32.to_radians(), 10f32.to_radians()));
        for at in [Quat::IDENTITY, near] {
            let mut p = body_alone(false, at);
            let before = p.body;
            assert!(f64::from(before.current().w.abs()) >= AT_NEUTRAL_W);
            let rest = p.apply(target, 0.1);
            assert_eq!(p.body, before, "not updated");
            assert_eq!(rest, target, "nothing taken from the target");
        }
    }

    /// `ApplyPart` (0x006CA150): a part that is off and not at neutral is updated toward the identity (`UnitW`, the update at
    /// 0x006CA203), and the target it was handed, not the identity, is then times the conjugate of where the part is.
    #[test]
    fn apply_part_0x006ca150_sends_a_part_that_is_off_back_and_takes_it_from_the_target() {
        let start = turn_of((30f32.to_radians(), 0.0));
        let target = turn_of((-20f32.to_radians(), 10f32.to_radians()));
        let mut p = body_alone(false, start);
        let rest = p.apply(target, 0.1);
        let mut alone = controller_at(start);
        alone.update(0.1, Quat::IDENTITY);
        assert_eq!(p.body.current(), alone.current());
        assert!((yaw_degrees(&p.body) - 29.0).abs() < 1e-2, "{}", yaw_degrees(&p.body));
        assert_eq!(rest, target * p.body.current().conjugate());
        assert_ne!(
            rest,
            p.body.current().conjugate(),
            "the target handed, not the identity"
        );
    }

    /// `ApplyPart` (0x006CA150): the at-neutral test is the part's float |w| against the double 0.9999 ([`AT_NEUTRAL_W`], FCOMP
    /// double at 0x006CA1C3), so a part whose |w| is the f32 nearest 0.9999, just under it, is not at neutral and is sent back.
    #[test]
    fn apply_part_0x006ca150_tests_neutral_against_the_double() {
        let nearest = AT_NEUTRAL_W as f32;
        assert!(f64::from(nearest) < AT_NEUTRAL_W);
        let half = (AT_NEUTRAL_W.acos() * 2.0) as f32;
        let at = (-20_000..20_000)
            .map(|i| controller_at(turn_of((half + i as f32 * 1e-8, 0.0))))
            .find(|c| c.current().w.abs() == nearest)
            .expect("a yaw whose quaternion has w the f32 nearest 0.9999");
        let mut p = body_alone(false, Quat::IDENTITY);
        p.body = at;
        p.apply(Quat::IDENTITY, 10.0);
        assert_ne!(p.body.current(), at.current(), "sent back");
        assert!(yaw_degrees(&p.body).abs() < 1e-4, "{}", yaw_degrees(&p.body));
    }

    /// A sweep 6 s clips give: their length less the placeholder frame (`StartClips` 0x007F5A20).
    fn sweep_of_six() -> f32 {
        6.0 - FRAME_SECONDS
    }

    /// PartLookAtController::NormalizedToClipTime 0x007F53C0: the sweep's start is one frame in (the double at 0x00B231B8), past the
    /// placeholder first frame.
    #[test]
    fn normalized_to_clip_time_0x007f53c0_the_start_is_one_frame_in() {
        assert_eq!(normalized_to_clip_time(sweep_of_six(), 0.0), FRAME_SECONDS);
        assert_eq!(normalized_to_clip_time(0.0, 0.7), FRAME_SECONDS);
    }

    /// PartLookAtController::NormalizedToClipTime 0x007F53C0: the sweep's end is the clips' whole length, the sweep plus the frame.
    #[test]
    fn normalized_to_clip_time_0x007f53c0_the_end_is_the_clips_length() {
        let end = normalized_to_clip_time(sweep_of_six(), 1.0);
        assert!((end - 6.0).abs() < 1e-6, "{end}");
        assert_eq!(end, (f64::from(sweep_of_six()) + f64::from(FRAME_SECONDS)) as f32);
    }

    /// PartLookAtController::NormalizedToClipTime 0x007F53C0: linear in u (FMUL 0x007F53C3, FADD 0x007F53C7), nothing clamped: a u
    /// outside 0..1 goes past the ends.
    #[test]
    fn normalized_to_clip_time_0x007f53c0_is_linear_and_unclamped() {
        let s = 3.0;
        assert_eq!(normalized_to_clip_time(s, 0.5), (1.5 + f64::from(FRAME_SECONDS)) as f32);
        assert_eq!(normalized_to_clip_time(s, 2.0), (6.0 + f64::from(FRAME_SECONDS)) as f32);
        assert_eq!(
            normalized_to_clip_time(s, -1.0),
            (-3.0 + f64::from(FRAME_SECONDS)) as f32
        );
    }

    /// PartLookAtController::NormalizedToClipTime 0x007F53C0: the product is added to the frame unrounded and the sum is stored
    /// as a float once (0x007F53CD). Some u then differs from rounding the product to a float first.
    #[test]
    fn normalized_to_clip_time_0x007f53c0_rounds_once() {
        let s = sweep_of_six();
        let mut differs = false;
        for i in 0..=10_000 {
            let u = i as f32 / 10_000.0;
            let got = normalized_to_clip_time(s, u);
            assert_eq!(
                got,
                (f64::from(s) * f64::from(u) + f64::from(FRAME_SECONDS)) as f32,
                "{u}"
            );
            differs |= got != s * u + FRAME_SECONDS;
        }
        assert!(differs, "no u tells one rounding from two");
    }

    /// PartLookAtController::Update 0x007F53E0 hands NormalizedToClipTime the clamped yaw's place in the sweep,
    /// (yaw - min) / (max - min). Straight ahead, the middle of a symmetric range, the time is the sweep's half exactly. Turned
    /// past either end, it is the sweep's start or its end.
    #[test]
    fn normalized_to_clip_time_0x007f53c0_update_hands_it_the_yaws_place() {
        let cfg = PartConfig::shipped()[HEAD];
        // The sweep the controller holds for 6 s clips (`StartClips` 0x007F5A20).
        let sweep = start_clips_sweep_length(cfg.rows[0], 6.0);
        let at = |yaw: f32| {
            let mut c = Controller::new(cfg, Some(6.0));
            c.update(10.0, turn_of((yaw.to_radians(), 0.0)));
            c.clip_time()
        };
        assert_eq!(at(0.0), normalized_to_clip_time(sweep, 0.5));
        let (start, end) = (normalized_to_clip_time(sweep, 0.0), normalized_to_clip_time(sweep, 1.0));
        let (left, right) = (at(-90.0), at(90.0));
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(
            (near(left, start) && near(right, end)) || (near(left, end) && near(right, start)),
            "{left} {right}"
        );
    }

    /// The clips' pose: the yaw sets the time in the clips from -45 degrees at their start to +45 at their end, the pitch the
    /// up or the down clip's weight and the centre the rest.
    #[test]
    fn the_pose_is_the_sweep_and_the_weights() {
        let mut c = Controller::new(PartConfig::shipped()[HEAD], Some(6.0));
        c.update(10.0, turn_of((0.0, 0.0)));
        let pose = c.pose();
        assert_eq!(pose.weights, [1.0, 0.0, 0.0]);
        assert!((c.clip_time() - (0.5 * (6.0 - 1.0 / 30.0) + 1.0 / 30.0)).abs() < 1e-5);
        c.update(10.0, turn_of((0.0, 5f32.to_radians())));
        let pose = c.pose();
        assert!((pose.weights[1] - 5.0 / 45.0).abs() < 1e-3 && pose.weights[2] == 0.0);
        assert!((pose.weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        c.update(10.0, turn_of((0.0, -5f32.to_radians())));
        assert!((c.pose().weights[2] - 5.0 / 45.0).abs() < 1e-3);
    }

    /// 0x007F58AC to 0x007F593C: the clips are written only when a weight or the time moved by 0.0001 from what they hold; the
    /// constructor's `StartClips` forces the first write (the centre, weight 1).
    #[test]
    fn the_clips_are_written_only_on_a_change() {
        let mut c = Controller::new(PartConfig::shipped()[HEAD], Some(6.0));
        assert_eq!(c.pose().weights, [1.0, 0.0, 0.0], "StartClips' forced write");
        let held = c.pose();
        // A turn of a hundredth of a degree moves the time by 6 s x (0.01 / 90) = 0.0007 s: under the weights' 0.0001, over the time's.
        c.update(10.0, turn_of((0.001f32.to_radians(), 0.0)));
        assert_eq!(c.pose(), held, "a time moved by less than 0.0001 is not written");
        c.update(10.0, turn_of((1.0f32.to_radians(), 0.0)));
        assert_ne!(c.pose().time, held.time);
        assert_eq!(
            Controller::new(PartConfig::shipped()[HEAD], None).pose(),
            Pose::default()
        );
    }

    /// The aim is rebuilt only when asked for: a target set looks at it (yaw and pitch each held to a quarter turn, taken against
    /// the reference: the creature's orientation times the eye offset), and losing it falls back to the neutral offset, never to
    /// the last target (`RecomputeTargetRotation` 0x006CA250).
    #[test]
    fn an_aim_follows_its_target_and_falls_back_to_the_neutral() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some(Vec3::new(0.0, 5.0, 0.0)));
        assert_eq!(aim.recompute_target_rotation(), Quat::IDENTITY);
        // Behind the creature: the yaw is held at a quarter turn, not the half turn.
        aim.set_target_position(Some(Vec3::new(0.0, -5.0, 0.0)));
        let q = aim.recompute_target_rotation();
        assert!(angle_of(q) <= std::f32::consts::FRAC_PI_2 + 1e-3);
        aim.set_neutral_offset(17.0, 0.0);
        aim.set_target_position(None);
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(17.0, 0.0, 0.0)
        );
        assert!(!aim.is_dirty());
        aim.mode = Mode::Off;
        aim.set_neutral_offset(0.0, 0.0);
        assert_eq!(aim.recompute_target_rotation(), Quat::IDENTITY);
    }

    /// The target is turned by the creature's orientation, so a creature facing its target has no turn to make, and one turned
    /// 0.5 rad from it has that turn; the eye offset turns the reference too, and clearing it (a line's start) puts it back.
    #[test]
    fn the_aim_is_taken_against_the_orientation_and_the_eye_offset() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        // Facing 0.5 rad to the left of the target straight ahead (+y): the aim turns back 0.5.
        aim.place(Vec3::ZERO, Quat::from_yaw_pitch(0.5, 0.0), Quat::IDENTITY);
        aim.set_target_position(Some(Vec3::new(0.0, 5.0, 0.0)));
        let (yaw, pitch) = yaw_pitch(aim.recompute_target_rotation());
        assert!((yaw + 0.5).abs() < 1e-4 && pitch.abs() < 1e-4);
        // An offset of 0.2 the same way adds to the reference.
        aim.place(
            Vec3::ZERO,
            Quat::from_yaw_pitch(0.5, 0.0),
            Quat::from_yaw_pitch(0.2, 0.0),
        );
        let (yaw, _) = yaw_pitch(aim.recompute_target_rotation());
        assert!((yaw + 0.7).abs() < 1e-4);
        // A line's start clears it and keeps it: the model's offset is then not taken.
        aim.hold_clear_offset();
        aim.place(
            Vec3::ZERO,
            Quat::from_yaw_pitch(0.5, 0.0),
            Quat::from_yaw_pitch(0.2, 0.0),
        );
        let (yaw, _) = yaw_pitch(aim.recompute_target_rotation());
        assert!((yaw + 0.5).abs() < 1e-4);
        // The conversation's end lets the model's offset in again.
        aim.release_offset();
        aim.place(
            Vec3::ZERO,
            Quat::from_yaw_pitch(0.5, 0.0),
            Quat::from_yaw_pitch(0.2, 0.0),
        );
        let (yaw, _) = yaw_pitch(aim.recompute_target_rotation());
        assert!((yaw + 0.7).abs() < 1e-4);
    }

    /// `SetLookAtEnabled` (0x0069EA50): turning an updating look-at off calls `ResetToNeutral` (0x006CAB90, the CALL at
    /// 0x0069EA77), which snaps the parts to neutral and enables an automatic look-at again, so its mode goes on as it was;
    /// then the byte is cleared (0x0069EA7C).
    #[test]
    fn set_look_at_enabled_0x0069ea50_off_from_on_returns_to_neutral() {
        let mut p = parts([true; 3]);
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        assert!(aim.is_updating(), "a new look-at updates");
        run(&mut p, (0.6, 0.0), 1.0);
        assert!(angle_of(p.head.current()) > 0.1);
        aim.set_look_at_enabled(false, &mut p);
        assert!(!aim.is_updating());
        assert!(angle_of(p.head.current()) < 1e-6 && angle_of(p.eyes.current()) < 1e-6);
        assert_eq!(
            aim.mode,
            Mode::Automatic,
            "ResetToNeutral enables an automatic look-at again"
        );
        // A look-at that was off stays off through the reset.
        let mut off = Aim::default();
        off.set_look_at_enabled(false, &mut p);
        assert_eq!(off.mode, Mode::Off);
        assert!(!off.is_updating());
    }

    /// `SetLookAtEnabled` (0x0069EA50): turning it on, from on (JNZ at 0x0069EA63) or from off (0x0069EA87), sets the byte
    /// and nothing else: the parts stay turned and the mode as it was.
    #[test]
    fn set_look_at_enabled_0x0069ea50_on_only_sets_the_byte() {
        let mut p = parts([true; 3]);
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        run(&mut p, (0.6, 0.0), 1.0);
        let held = p.head.current();
        aim.set_look_at_enabled(true, &mut p);
        assert!(aim.is_updating());
        assert_eq!(p.head.current(), held, "on from on: no reset");
        assert_eq!(aim.mode, Mode::Automatic);
        aim.set_look_at_enabled(false, &mut p);
        run(&mut p, (0.6, 0.0), 1.0);
        let held = p.head.current();
        aim.set_look_at_enabled(true, &mut p);
        assert!(aim.is_updating());
        assert_eq!(p.head.current(), held, "on from off: no reset");
        assert_eq!(aim.mode, Mode::Automatic);
    }

    /// `SetLookAtEnabled` (0x0069EA50): turning it off while it is off (the byte clear, JZ at 0x0069EA5A) does not reset it:
    /// what is turned stays turned.
    #[test]
    fn set_look_at_enabled_0x0069ea50_off_from_off_does_not_reset() {
        let mut p = parts([true; 3]);
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_look_at_enabled(false, &mut p);
        run(&mut p, (0.6, 0.0), 1.0);
        let held = p.head.current();
        assert!(angle_of(held) > 0.1);
        aim.set_look_at_enabled(false, &mut p);
        assert_eq!(p.head.current(), held);
        assert_eq!(aim.mode, Mode::Automatic);
        assert!(!aim.is_updating());
    }

    /// `CCCreature::CCCreature` (0x006B9ED0) sets the updating byte +0x76C to 1 (0x006BA383): a new creature's look-at updates,
    /// and the first `SetLookAtEnabled(false)` (0x0069EA50) finds it on and resets it to neutral.
    #[test]
    fn cc_creature_0x006b9ed0_starts_the_look_at_updating() {
        assert!(Aim::default().is_updating());
        let mut p = parts([true; 3]);
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        run(&mut p, (0.6, 0.0), 1.0);
        assert!(angle_of(p.head.current()) > 0.1);
        aim.set_look_at_enabled(false, &mut p);
        assert!(angle_of(p.head.current()) < 1e-6, "the first off resets");
    }

    /// `CCCreature::CCCreature` (0x006B9ED0) leaves the look-at null (+0x768, 0x006BA377), so the first `GetLookAt` makes it as
    /// `LookAt::LookAt` (0x006CA690) and `InitState` (0x006C9F80) do: mode off, no target, an identity neutral, the aim dirty,
    /// enabled, the eye offset not kept (the model's offset is taken at a placement).
    #[test]
    fn cc_creature_0x006b9ed0_makes_the_look_at_in_its_initial_state() {
        let mut aim = Aim::default();
        assert_eq!(aim.mode, Mode::Off);
        assert!(aim.enabled);
        assert!(aim.is_dirty());
        assert_eq!(aim.recompute_target_rotation(), Quat::IDENTITY);
        // With no target, an automatic look-at aims at the neutral, the identity.
        let mut automatic = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        assert_eq!(automatic.recompute_target_rotation(), Quat::IDENTITY);
        // The offset is not kept: a placement takes the model's.
        let turn = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let forward = Aim::default().place(Vec3::ZERO, Quat::IDENTITY, turn);
        let expected = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
        assert!((forward - expected).length() < 1e-6, "{forward:?}");
    }

    /// `Actor::RealignOrientation` (0x007D0850): `SetEyePlacement` (the call at 0x007D09A7) always takes the eye and the orientation,
    /// and the model's offset only when the flags pass it; else the look-at keeps the offset it holds. The dot is of the model's
    /// offset with the one held (`Dot4` 0x004CB3B0 on +0x110, 0x007D0935), not with no turn.
    #[test]
    fn realign_orientation_0x007d0850_places_the_eyes_and_passes_the_offset_as_the_flags_say() {
        let held = Quat::from_yaw_pitch_roll(40.0, 0.0, 0.0);
        let near = Quat::from_yaw_pitch_roll(41.0, 0.0, 0.0);
        let far = Quat::from_yaw_pitch_roll(80.0, 0.0, 0.0);
        let eye = Vec3::new(1.0, 2.0, 3.0);
        let orientation = Quat::from_yaw_pitch_roll(15.0, 0.0, 0.0);
        let holding = || {
            let mut aim = Aim::default();
            aim.set_eye_placement(Some(Vec3::ZERO), Some(Quat::IDENTITY), Some(held));
            aim
        };
        let asking = || Realign {
            offset: true,
            ..Realign::default()
        };

        // Near the one held (1 degree), though 41 degrees from no turn: dropped, the held offset kept.
        let mut aim = holding();
        let mut r = asking();
        aim.realign_placement(eye, orientation, near, &mut r);
        let mut expected = holding();
        expected.set_eye_placement(Some(eye), Some(orientation), None);
        assert_eq!(aim, expected);
        assert!(!r.passed);

        // Beyond the limit of the one held: passed.
        let mut aim = holding();
        let mut r = asking();
        aim.realign_placement(eye, orientation, far, &mut r);
        let mut expected = holding();
        expected.set_eye_placement(Some(eye), Some(orientation), Some(far));
        assert_eq!(aim, expected);
        assert!(r.passed);

        // No offset asked for: the eye and orientation still placed, the offset kept.
        let mut aim = holding();
        let mut r = Realign::default();
        aim.realign_placement(eye, orientation, far, &mut r);
        let mut expected = holding();
        expected.set_eye_placement(Some(eye), Some(orientation), None);
        assert_eq!(aim, expected);
    }

    /// `LookAt::InitState` (0x006C9F80): both part sets have the eyes and head on and the body off (+0x08..+0x0A and +0x0B..+0x0D
    /// = 1, 1, 0), and the primary set is the one in use (+0x0E = 0); the loaded shot's record starts from the same alternate set.
    #[test]
    fn init_state_0x006c9f80_has_the_eyes_and_head_on_and_the_body_off() {
        let parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
        assert_eq!(parts.switches.primary, [true, true, false]);
        assert_eq!(parts.switches.alternate, [true, true, false]);
        assert!(!parts.switches.loaded);
        assert_eq!(parts.switches.in_use(), [true, true, false]);
        let shots = crate::game::end_shared::LoadedShots::default();
        assert_eq!(shots.look_parts, [true, true, false]);
        assert!(!shots.look_loaded);
    }

    /// `LookAt::InitState` (0x006C9F80): the mode (+0xDC) starts off.
    #[test]
    fn init_state_0x006c9f80_starts_off() {
        assert_eq!(Aim::default().mode, Mode::Off);
    }

    /// `LookAt::InitState` (0x006C9F80): there is no target (+0x130 = 0), so an automatic look-at aims at its neutral.
    #[test]
    fn init_state_0x006c9f80_starts_with_no_target() {
        let aim = Aim::default();
        assert!(!aim.is_aimed());
        let mut automatic = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        automatic.set_neutral_offset(30.0, 10.0);
        assert_eq!(
            automatic.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(30.0, 10.0, 0.0)
        );
    }

    /// `LookAt::InitState` (0x006C9F80): the aim starts dirty (+0x144 = 1), so the first recompute rebuilds it.
    #[test]
    fn init_state_0x006c9f80_starts_dirty() {
        let mut aim = Aim::default();
        assert!(aim.is_dirty());
        aim.recompute_target_rotation();
        assert!(!aim.is_dirty());
    }

    /// `LookAt::InitState` (0x006C9F80): the look-at starts enabled (+0x16C = 1) and the eye offset not kept (+0x16D = 0), so a
    /// placement takes the model's offset.
    #[test]
    fn init_state_0x006c9f80_starts_enabled_with_the_offset_not_kept() {
        assert!(Aim::default().enabled);
        let turn = Quat::from_yaw_pitch_roll(45.0, 0.0, 0.0);
        let forward = Aim::default().place(Vec3::ZERO, Quat::IDENTITY, turn);
        let expected = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
        assert!((forward - expected).length() < 1e-6, "{forward:?}");
    }

    /// `LookAt::InitState` (0x006C9F80): the glance countdown (+0x148) starts at 0, so the first automatic update decides at once
    /// (here even with no time passed) and draws the time to the next decision.
    #[test]
    fn init_state_0x006c9f80_decides_a_glance_on_the_first_update() {
        let mut g = Glance::default();
        assert_eq!(g.next, 0);
        let globals = Globals::shipped();
        g.decide(0.0, false, 7, &globals, &mut Randoms::default());
        assert!((1500..4000).contains(&g.next), "{}", g.next);
    }

    /// `LookAt::InitState` (0x006C9F80): the candidate slots start empty (-1); the glance's (slot 3, +0x158) holds no object.
    #[test]
    fn init_state_0x006c9f80_starts_with_the_glance_slot_empty() {
        assert_eq!(Glance::default().target, None);
    }

    /// `CCCreature::GetLookAt` (0x0069E9D0) makes the look-at only while +0x768 is null (the JNZ at 0x0069E9FB) and returns
    /// the one held after (0x0069EA2C): what a caller set on it is still there for the next, not put back to the starting state.
    #[test]
    fn get_look_at_0x0069e9d0_keeps_the_look_at_it_made() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_neutral_offset(30.0, 0.0);
        aim.set_target_position(Some(Vec3::new(0.0, 5.0, 0.0)));
        let rotation = aim.recompute_target_rotation();
        // The next use finds the same look-at: its mode, target and aim kept, nothing to rebuild.
        assert_ne!(aim, Aim::default());
        assert_eq!(aim.mode, Mode::Automatic);
        assert!(aim.is_aimed());
        assert!(!aim.is_dirty());
        assert_eq!(aim.recompute_target_rotation(), rotation);
        // With the target gone, the neutral it was given is still the one aimed at.
        aim.set_target_position(None);
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0)
        );
    }

    /// `SetLookAtEnabled` (0x0069EA50): the byte ends as given on every path (0x0069EA7C, 0x0069EA8B), whatever it was.
    #[test]
    fn set_look_at_enabled_0x0069ea50_stores_the_value_given() {
        let mut p = parts([true; 3]);
        let mut aim = Aim::default();
        for (on, expected) in [
            (false, false),
            (false, false),
            (true, true),
            (true, true),
            (false, false),
        ] {
            aim.set_look_at_enabled(on, &mut p);
            assert_eq!(aim.is_updating(), expected);
        }
    }

    /// `ResetToNeutralNoRestart` (0x006CAB40) snaps the parts to neutral and leaves the mode off, where `ResetToNeutral` (0x006CAB90) enables
    /// an automatic look-at again; `StartPartClips` (0x006C9EF0) then writes the clips at where the parts are, a part without clips none.
    #[test]
    fn reset_to_neutral_no_restart_leaves_the_look_at_off() {
        let on = || Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        /// Fixture: the turn the parts are given before the reset, radians, and for how long.
        const TURN: (f32, f32) = (0.6, 0.0);
        /// Fixture: seconds the turn runs.
        const TURN_SECONDS: f32 = 1.0;
        /// Fixture: the least angle a turned part has, and the most a reset one.
        const TURNED: f32 = 0.1;
        /// Fixture: how near neutral a reset part is.
        const NEUTRAL_EPSILON: f32 = 1e-6;
        let mut p = parts([true, true, false]);
        run(&mut p, TURN, TURN_SECONDS);
        assert!(angle_of(p.head.current()) > TURNED);
        let mut aim = on();
        aim.reset_to_neutral_no_restart(&mut p);
        assert_eq!(aim.mode, Mode::Off, "not enabled again");
        assert!(angle_of(p.head.current()) < NEUTRAL_EPSILON && angle_of(p.eyes.current()) < NEUTRAL_EPSILON);
        p.start_part_clips();
        assert_eq!(
            p.head.pose().weights,
            [1.0, 0.0, 0.0],
            "StartClips' forced write puts the clips at the centre"
        );
        assert_eq!(p.body.pose(), Pose::default(), "a part with no clips is not written");
        // The restarting variant ends in Enable.
        let mut p = parts([true; 3]);
        let mut restarted = on();
        restarted.reset_to_neutral(&mut p);
        assert_eq!(restarted.mode, Mode::Automatic);
        // An off look-at stays off.
        let mut off = Aim::default();
        off.reset_to_neutral_no_restart(&mut p);
        assert_eq!(off.mode, Mode::Off);
    }

    /// `ResetToNeutralNoRestart` (0x006CAB40) on an automatic look-at: one `Apply` with the returning aim (the identity) and
    /// [`RESET_TO_NEUTRAL_DT`] snaps every turned part to neutral in that single call.
    #[test]
    fn reset_to_neutral_no_restart_snaps_an_automatic_look_at_to_neutral() {
        let mut p = parts([true; 3]);
        p.switches.primary = [true; 3];
        run(&mut p, (0.6, 0.3), 1.0);
        assert_ne!(p.head.current(), Quat::IDENTITY);
        assert_ne!(p.eyes.current(), Quat::IDENTITY);
        assert_ne!(p.body.current(), Quat::IDENTITY);
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.reset_to_neutral_no_restart(&mut p);
        for c in [p.eyes, p.head, p.body] {
            assert!(angle_of(c.current()) < 1e-6, "{:?}", c.current());
        }
    }

    /// `ResetToNeutralNoRestart` (0x006CAB40) ends with the mode 0 whatever it was (0x006CAB74), and an automatic look-at is not
    /// enabled again, unlike `ResetToNeutral` (0x006CAB90).
    #[test]
    fn reset_to_neutral_no_restart_ends_off_from_every_mode() {
        for mode in [Mode::Off, Mode::Automatic, Mode::Returning] {
            let mut p = parts([true; 3]);
            run(&mut p, (0.6, 0.0), 1.0);
            let mut aim = Aim { mode, ..Aim::default() };
            aim.reset_to_neutral_no_restart(&mut p);
            assert_eq!(aim.mode, Mode::Off, "from {mode:?}");
        }
    }

    /// `ResetToNeutralNoRestart` (0x006CAB40) sets the three blend timers (+0x24, +0x68, +0xAC) to -1.0 in every mode
    /// (0x006CAB7E to 0x006CAB84): a turn in hand is forgotten even where the look-at was off and no `Apply` ran.
    #[test]
    fn reset_to_neutral_no_restart_forgets_the_turns_in_every_mode() {
        for mode in [Mode::Off, Mode::Automatic, Mode::Returning] {
            let mut p = parts([true; 3]);
            p.switches.primary = [true; 3];
            // Two frames: every part is mid-turn, its speed not yet back at -1.
            run(&mut p, (0.6, 0.0), 2.0 / 60.0);
            let mut aim = Aim { mode, ..Aim::default() };
            let mut expected = p;
            if mode != Mode::Off {
                expected.apply(Quat::IDENTITY, RESET_TO_NEUTRAL_DT);
            }
            let unforgotten = expected;
            expected.forget_turns();
            if mode == Mode::Off {
                assert_ne!(unforgotten, expected, "the parts are mid-turn");
            }
            aim.reset_to_neutral_no_restart(&mut p);
            assert_eq!(p, expected, "from {mode:?}");
        }
    }

    /// An off look-at is not applied (`Apply` exits in mode 0, 0x006CA996): a part left turned stays where it is.
    #[test]
    fn reset_to_neutral_no_restart_leaves_an_off_look_ats_parts_turned() {
        let mut p = parts([true; 3]);
        run(&mut p, (0.6, 0.0), 1.0);
        let head = p.head.current();
        let eyes = p.eyes.current();
        assert!(angle_of(head) > 0.1);
        let mut aim = Aim::default();
        aim.reset_to_neutral_no_restart(&mut p);
        assert_eq!(p.head.current(), head);
        assert_eq!(p.eyes.current(), eyes);
        assert_eq!(aim.mode, Mode::Off);
    }

    /// A returning look-at (mode 2) passes the mode-not-0 test (0x006CAB43) too: its parts are snapped to neutral.
    #[test]
    fn reset_to_neutral_no_restart_snaps_a_returning_look_at() {
        let mut p = parts([true; 3]);
        run(&mut p, (0.6, 0.0), 1.0);
        assert!(angle_of(p.head.current()) > 0.1);
        let mut aim = Aim {
            mode: Mode::Returning,
            ..Aim::default()
        };
        aim.reset_to_neutral_no_restart(&mut p);
        assert!(angle_of(p.head.current()) < 1e-6 && angle_of(p.eyes.current()) < 1e-6);
    }

    /// `Apply` (0x006CA990) inside the reset sends a part that is switched off but left turned to neutral too (`ApplyPart`
    /// 0x006CA150 updates an off part toward the identity), so the reset snaps it as well.
    #[test]
    fn reset_to_neutral_no_restart_snaps_a_switched_off_part() {
        let mut p = parts([true; 3]);
        p.switches.primary = [true; 3];
        run(&mut p, (0.6, 0.3), 1.0);
        assert!(angle_of(p.body.current()) > 0.1);
        p.switches.primary = [false; 3];
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.reset_to_neutral_no_restart(&mut p);
        for c in [p.eyes, p.head, p.body] {
            assert!(angle_of(c.current()) < 1e-6, "{:?}", c.current());
        }
    }

    /// A point ahead is yaw 0, one to the creature's left (the game's +x negative: facing 0 is along +y) is positive about
    /// the exe's sign; the first of the four slots near enough (strictly under its squared limit) and in front (the dot of the forward and
    /// the unit direction above 0, 0x006CB0A8) is the aim.
    #[test]
    fn the_aim_is_the_first_slot_in_front_and_in_range() {
        let eye = Vec3::new(0.0, 0.0, 1.6);
        let ahead = Vec3::new(0.0, 1.0, 0.0);
        let (yaw, pitch) = angles(eye, 0.0, Vec3::new(0.0, 3.0, 1.6));
        assert!(yaw.abs() < 1e-6 && pitch.abs() < 1e-6);
        let (yaw, _) = angles(eye, 0.0, Vec3::new(-3.0, 0.0, 1.6));
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
        let limits = Globals::shipped().slot_limits();
        // Slot 1 behind, slot 3 in front and near: slot 3.
        let found = pick(
            eye,
            ahead,
            [
                None,
                Some(Vec3::new(0.0, -2.0, 1.6)),
                None,
                Some(Vec3::new(0.0, 3.0, 1.6)),
            ],
            limits,
        );
        assert_eq!(found, Some(Vec3::new(0.0, 3.0, 1.6)));
        // Slot 3 at 6 m is past its 5 m; slot 2 (the player-select's) takes 25 m.
        assert!(pick(eye, ahead, [None, None, None, Some(Vec3::new(0.0, 6.0, 1.6))], limits).is_none());
        assert!(pick(eye, ahead, [None, None, Some(Vec3::new(0.0, 6.0, 1.6)), None], limits).is_some());
        // Straight to the left the dot is 0, not above it: not in front.
        let first = pick(
            eye,
            ahead,
            [
                Some(Vec3::new(-3.0, 0.0, 1.6)),
                None,
                None,
                Some(Vec3::new(0.0, 3.0, 1.6)),
            ],
            limits,
        );
        assert_eq!(first, Some(Vec3::new(0.0, 3.0, 1.6)));
        let slanted = pick(eye, ahead, [Some(Vec3::new(-3.0, 3.0, 1.6)), None, None, None], limits);
        assert_eq!(slanted, Some(Vec3::new(-3.0, 3.0, 1.6)));
        // The forward is the aim's, 3-D: a creature looking up sees what is above it, not what is behind that.
        let up = Vec3::new(0.0, 0.0, 1.0);
        assert!(pick(eye, up, [Some(Vec3::new(0.0, 0.5, 3.6)), None, None, None], limits).is_some());
        assert!(pick(eye, up, [Some(Vec3::new(0.0, 0.5, 0.6)), None, None, None], limits).is_none());
        // A direction under 1 mm is the normalizer's (1, 0, 0) (0x00451A64): in front of a forward along x, not of one along y.
        assert!(pick(eye, Vec3::new(1.0, 0.0, 0.0), [Some(eye), None, None, None], limits).is_some());
        assert!(pick(eye, ahead, [Some(eye), None, None, None], limits).is_none());
    }

    /// The eyes are the model's crust hook 5, else 6, else 1; a model with none has its object's own place (0x006CA4AC to 0x006CA4E6,
    /// 0x006CAC26 to 0x006CAC3F); the hook `aimInfo` names is tried first, and its point beats any model (0x006CA46C).
    #[test]
    fn the_eyes_are_the_first_eye_hook_the_model_has() {
        let at = |x| Vec3::new(x, 0.0, 1.7);
        let pose = |ids: &[i32]| ModelPose {
            hooks: ids.iter().map(|&i| (i, at(i as f32), Quat::IDENTITY)).collect(),
            turn: Quat::IDENTITY,
        };
        let place = |pose: &ModelPose, aim: Option<&AimInfo>| {
            object_eye_placement(
                Some(pose),
                Vec3::new(9.0, 9.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                None,
                aim,
            )
            .position
        };
        assert_eq!(place(&pose(&[1, 6, 5]), None), at(5.0));
        assert_eq!(place(&pose(&[1, 6]), None), at(6.0));
        assert_eq!(place(&pose(&[1]), None), at(1.0));
        assert_eq!(place(&pose(&[2]), None), Vec3::new(9.0, 9.0, 0.0));
        let named = AimInfo { hook: 6, point: None };
        assert_eq!(place(&pose(&[1, 6, 5]), Some(&named)), at(6.0));
        assert_eq!(
            place(&pose(&[1, 5]), Some(&named)),
            at(5.0),
            "a hook the model lacks falls to 5"
        );
        let point = AimInfo {
            hook: 6,
            point: Some(Vec3::new(3.0, 3.0, 3.0)),
        };
        assert_eq!(place(&pose(&[1, 6, 5]), Some(&point)), Vec3::new(3.0, 3.0, 3.0));
        assert_eq!(
            object_eye_placement(
                None,
                Vec3::new(9.0, 9.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                None,
                Some(&point)
            )
            .position,
            Vec3::new(3.0, 3.0, 3.0)
        );
    }

    /// `ECDynArray::At` (0x00544CB0) with index 0 from `FindCrustHookNode` (0x00547D20): of a hook id the model has more than once,
    /// the node found is the first in the model's order (0x00544CCB to 0x00544CCD), as the host wrote `crust_nodes`.
    #[test]
    fn at_0x00544cb0_the_first_node_of_a_hook_id_is_the_one_found() {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "", area, Vec3::new(9.0, 9.0, 0.0));
        world.model_state_mut(creature).unwrap().posed.crust_nodes = vec![
            (1, Vec3::new(1.0, 0.0, 0.0)),
            (5, Vec3::new(2.0, 0.0, 0.0)),
            (5, Vec3::new(3.0, 0.0, 0.0)),
        ];
        assert_eq!(eyes_of(&world, creature, None), Some(Vec3::new(2.0, 0.0, 0.0)));
        let named = AimInfo { hook: 1, point: None };
        assert_eq!(eyes_of(&world, creature, Some(&named)), Some(Vec3::new(1.0, 0.0, 0.0)));
    }

    /// `LookAt::GetObjectEyePlacement` (0x006CABF0) asks the object's current model (`CCObject::GetCurrentModel` 0x006958D0)
    /// whatever its class: a placeable posed with hook 1 has its eyes there, not at its origin; one with no hook has its origin.
    #[test]
    fn at_0x006cabf0_a_placeables_eyes_are_its_models_hook() {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let chest = world.add(ObjectType::Placeable, "p", "", area, Vec3::new(9.0, 9.0, 0.0));
        assert_eq!(eyes_of(&world, chest, None), Some(Vec3::new(9.0, 9.0, 0.0)));
        world.model_state_mut(chest).unwrap().posed.crust_nodes = vec![(1, Vec3::new(9.0, 9.0, 0.6))];
        assert_eq!(eyes_of(&world, chest, None), Some(Vec3::new(9.0, 9.0, 0.6)));
    }

    /// `ECDynArray::At` (0x00544CB0): an id with no node gives no element (JNC 0x00544CC9), so `FindCrustHookNode` finds nothing
    /// and the next eye hook is tried; past the end of the model's hooks nothing is read.
    #[test]
    fn at_0x00544cb0_a_hook_id_the_model_lacks_finds_no_node() {
        let pose = ModelPose {
            hooks: vec![
                (6, Vec3::new(6.0, 0.0, 0.0), Quat::IDENTITY),
                (1, Vec3::new(1.0, 0.0, 0.0), Quat::IDENTITY),
            ],
            turn: Quat::IDENTITY,
        };
        let named = AimInfo { hook: 3, point: None };
        assert_eq!(
            model_eye_placement(Some(&pose), None, Some(&named)).unwrap().position,
            Vec3::new(6.0, 0.0, 0.0)
        );
        let only_one = ModelPose {
            hooks: vec![(2, Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY)],
            turn: Quat::IDENTITY,
        };
        assert_eq!(model_eye_placement(Some(&only_one), None, Some(&named)), None);
    }

    /// `ECDynArray::At` (0x00544CB0): an array never allocated (begin null, JZ 0x00544CB9) gives no element, so a creature with no
    /// crust nodes has no hook of any id and its eyes are its own place.
    #[test]
    fn at_0x00544cb0_a_model_with_no_nodes_finds_no_hook() {
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let creature = world.add(ObjectType::Creature, "c", "", area, Vec3::new(9.0, 9.0, 0.0));
        assert!(world.model_state(creature).unwrap().posed.crust_nodes.is_empty());
        let empty = ModelPose::of(&world.model_state(creature).unwrap().posed);
        assert_eq!(
            model_eye_placement(Some(&empty), None, Some(&AimInfo { hook: 5, point: None })),
            None
        );
        assert_eq!(eyes_of(&world, creature, None), Some(Vec3::new(9.0, 9.0, 0.0)));
    }

    /// The model's rotation is the eyes' orientation and, from hook 5 with the body part off or clipless, the offset is
    /// `conj(model) * ((hook * s_modelEyeRotation) * conj(head))` (0x006CA5BB to 0x006CA643); from another hook, or with the body
    /// part running, none. A model with none posed has the object's facing for its orientation, pitch included (0x006CAC3F).
    #[test]
    fn the_eye_offset_comes_from_hook_five_through_the_models_rotation() {
        let model = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let hook = Quat::from_yaw_pitch_roll(10.0, 20.0, 5.0);
        let pose = |id: i32| ModelPose {
            hooks: vec![(id, Vec3::new(1.0, 2.0, 3.0), hook)],
            turn: model,
        };
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0), Some(6.0), None]);
        parts.head.update(1.0, Quat::from_yaw_pitch_roll(12.0, 0.0, 0.0));
        let head = parts.head.current();
        let got = model_eye_placement(Some(&pose(5)), Some(&parts), None).unwrap();
        assert_eq!(got.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(got.rotation, Some(model));
        let want = model.conjugate() * ((hook * model_eye_rotation()) * head.conjugate());
        assert_eq!(got.up, Some(want));
        assert_eq!(
            model_eye_placement(Some(&pose(6)), Some(&parts), None).unwrap().up,
            Some(Quat::IDENTITY)
        );
        assert_eq!(
            model_eye_placement(Some(&pose(5)), None, None).unwrap().up,
            Some(Quat::IDENTITY)
        );
        // The body part on with its clips: no offset.
        let mut body = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
        body.switches.primary[2] = true;
        assert_eq!(
            model_eye_placement(Some(&pose(5)), Some(&body), None).unwrap().up,
            Some(Quat::IDENTITY)
        );
        // On, but with no clips: the offset is taken.
        let mut clipless = Parts::new(PartConfig::shipped(), [Some(6.0), Some(6.0), None]);
        clipless.switches.primary[2] = true;
        assert_ne!(
            model_eye_placement(Some(&pose(5)), Some(&clipless), None).unwrap().up,
            Some(Quat::IDENTITY)
        );
        // The static rotation is yaw -180, roll -90.
        assert_eq!(model_eye_rotation(), Quat::from_yaw_pitch_roll(-180.0, 0.0, -90.0));
        // No model: the facing, its elevation too.
        let tilted = Vec3::new(0.0, 1.0, 1.0).normalized();
        let fallback = object_eye_placement(None, Vec3::new(4.0, 5.0, 6.0), tilted, None, None);
        assert_eq!(fallback.position, Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(
            fallback.rotation,
            Some(Quat::from_yaw_pitch_roll(0.0, tilted.elevation(), 0.0))
        );
        assert_eq!(fallback.up, Some(Quat::IDENTITY));
    }

    /// The attack target is slot 0, and a loaded shot's projectile overrides it: its target when it has one (even gone from the world,
    /// 0x006CAD05 tests only -1), with its hook (+0x4A8) in the aim info; else the creature itself with the projectile's point.
    #[test]
    fn the_attack_slot_is_the_attack_target_or_the_loaded_shots() {
        use crate::game::combat::projectile::Flying;
        use crate::game::effects::projectiles::Projectile;
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let archer = world.add(ObjectType::Creature, "archer", "", area, Vec3::ZERO);
        let foe = world.add(ObjectType::Creature, "foe", "", area, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(attack_slot(&world, archer), AttackSlot::default());
        world.creature_data_mut(archer).combat.set_attack_target(Some(foe));
        assert_eq!(attack_slot(&world, archer).slot, Some(foe));
        let arrow = world.add(
            ObjectType::Projectile,
            "",
            "",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let shot = |target| Projectile {
            kind: 1,
            point: Vec3::new(7.0, 7.0, 1.0),
            target,
            crust: 0,
            hook: 6,
            wide_angle: false,
            event_target: crate::scripting::value::OBJECT_INVALID,
            owner: crate::scripting::value::OBJECT_INVALID,
            base_item: 0,
            phase: crate::game::effects::projectiles::Phase::Held,
            impact: None,
            flight: None,
            flying: Flying::new(Vec3::ZERO),
            hits: Vec::new(),
            last: 0.0,
            ..Default::default()
        };
        world.insert_part(arrow, shot(crate::scripting::value::OBJECT_INVALID));
        world
            .loaded_shots_mut(archer)
            .unwrap()
            .on_anim_event_projectile_load(arrow);
        let point = attack_slot(&world, archer);
        assert_eq!(point.slot, Some(archer));
        assert_eq!(point.aim.point, Some(Vec3::new(7.0, 7.0, 1.0)));
        world.insert_part(arrow, shot(foe));
        let object = attack_slot(&world, archer);
        assert_eq!((object.slot, object.aim.hook, object.aim.point), (Some(foe), 6, None));
        // A target gone from the world still fills the slot.
        world.insert_part(arrow, shot(4_000));
        assert_eq!(attack_slot(&world, archer).slot, Some(4_000));
    }

    /// `Lod::IsModelLevelAtMost2OrNull` 0x007C4970: no object and a model not made (-1) are in, levels 0 to 2 are in, above 2 is out.
    #[test]
    fn the_look_at_runs_in_full_to_model_level_two() {
        assert!(model_level_at_most_2_or_null(None));
        assert!(model_level_at_most_2_or_null(Some(-1)));
        assert!(model_level_at_most_2_or_null(Some(2)));
        assert!(!model_level_at_most_2_or_null(Some(3)));
    }

    /// 0x006CA250: the reference is on the left (conj(reference) * aim), a direction under 1 mm is (1, 0, 0) (yaw -90), and a NaN
    /// angle is held at -90.
    #[test]
    fn the_aim_takes_the_reference_on_the_left_and_the_exes_degenerate_cases() {
        let reference = Quat::from_yaw_pitch_roll(40.0, 25.0, 10.0);
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_eye_placement(Some(Vec3::ZERO), Some(reference), Some(Quat::IDENTITY));
        aim.set_target_position(Some(Vec3::new(0.0, 5.0, 2.0)));
        let d = Vec3::new(0.0, 5.0, 2.0).normalized();
        let want = (reference.conjugate() * Quat::from_yaw_pitch_roll(d.to_angle(), d.elevation(), 0.0)).normalize();
        let (yaw, pitch) = yaw_pitch(want);
        let degrees = |r: f32| (f64::from(r) * crate::math::angle::DEGREES_PER_RADIAN) as f32;
        let expected = Quat::from_yaw_pitch_roll(clamp_degrees(degrees(yaw)), clamp_degrees(degrees(pitch)), 0.0);
        assert_eq!(aim.recompute_target_rotation(), expected);
        let wrong = (Quat::from_yaw_pitch_roll(d.to_angle(), d.elevation(), 0.0) * reference.conjugate()).normalize();
        assert!(
            wrong.dot(want).abs() < 0.9999,
            "the two orders differ for this reference"
        );
        // A target on the eyes: the direction is (1, 0, 0), yaw -90 before the reference.
        let mut at_eyes = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        at_eyes.set_target_position(Some(Vec3::ZERO));
        let (yaw, pitch) = yaw_pitch(at_eyes.recompute_target_rotation());
        assert!((yaw + std::f32::consts::FRAC_PI_2).abs() < 1e-5 && pitch.abs() < 1e-5);
        assert_eq!(clamp_degrees(f32::NAN), -90.0);
        assert_eq!(
            (
                clamp_degrees(-90.0),
                clamp_degrees(95.0),
                clamp_degrees(90.0),
                clamp_degrees(12.0)
            ),
            (-90.0, 90.0, 90.0, 12.0)
        );
    }

    /// `Update` hands the candidates the forward (0, 1, 0) turned by orientation * the eye offset, and a kept offset is no offset
    /// there (0x006CAE5E: the exe passes none, and its local one is the identity).
    #[test]
    fn placing_the_eyes_gives_the_forward_of_orientation_times_offset() {
        let mut aim = Aim::default();
        let orientation = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0);
        let offset = Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0);
        let forward = aim.place(Vec3::ZERO, orientation, offset);
        assert_eq!(forward, (orientation * offset).rotate(Vec3::new(0.0, 1.0, 0.0)));
        aim.hold_clear_offset();
        let kept = aim.place(Vec3::ZERO, orientation, offset);
        assert_eq!(kept, orientation.rotate(Vec3::new(0.0, 1.0, 0.0)));
    }

    /// The decision draws a roll of 100 and the time to the next from the shared stream (38, then 7719 from its launch state): a
    /// roll under 70 looks at the player, the next time is 1500 plus the draw below 2500; the controlled creature has none, and a
    /// creature glancing at someone else counts nothing.
    #[test]
    fn a_glance_is_decided_from_the_shared_stream() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut g = Glance::default();
        g.decide(0.016, false, 7, &globals, &mut rng);
        assert_eq!(g.target, Some(7), "a roll of 38 is under 70");
        assert_eq!(g.next, 7719 % 2500 + 1500);
        let before = g.next;
        g.decide(0.5, false, 7, &globals, &mut rng);
        assert_eq!(g.next, before - 500);
        // Looking, a roll of 35 or more looks away (it takes half of 70).
        g.next = 0;
        let mut seen = [false; 2];
        for _ in 0..200 {
            g.next = 0;
            g.target = Some(7);
            g.decide(0.0, false, 7, &globals, &mut rng);
            seen[usize::from(g.target.is_some())] = true;
            assert!((1500..4000).contains(&g.next));
        }
        assert!(seen[0] && seen[1]);
        g.target = Some(9);
        g.next = 0;
        g.decide(1.0, false, 7, &globals, &mut rng);
        assert_eq!((g.target, g.next), (Some(9), 0));
        g.decide(0.01, true, 7, &globals, &mut rng);
        assert!(g.target.is_none());
    }

    /// The multiplier is drawn as a target is gained (0.75 to 1, the look-at's own stream) or lost (0.4 to 0.6, the shared one),
    /// and only then; the two streams are not each other's.
    #[test]
    fn the_multiplier_is_drawn_as_a_target_is_gained_or_lost() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut g = Glance::default();
        let mut aim = Aim::default();
        let mut parts = Parts::new(PartConfig::shipped(), [None; 3]);
        let there = Some(Vec3::new(0.0, 3.0, 0.0));
        let k = g
            .acquire(&mut aim, &mut parts, there, &globals, &mut rng)
            .expect("gained");
        assert!((k - (0.75 + 0.25 * 38.0 / 32767.0)).abs() < 1e-6);
        assert_eq!(g.acquire(&mut aim, &mut parts, there, &globals, &mut rng), None);
        let k = g.acquire(&mut aim, &mut parts, None, &globals, &mut rng).expect("lost");
        assert!(
            (k - (0.4 + 0.2 * 38.0 / 32767.0)).abs() < 1e-6,
            "the shared stream's first unit"
        );
        assert_eq!(g.acquire(&mut aim, &mut parts, None, &globals, &mut rng), None);
        assert_eq!(g.multiplier, k);
    }

    /// `CCCreature::UpdateLookAt` (0x0069EAF0) tests the updating byte (+0x76C) before anything `LookAt::Update` does (the JZ at
    /// 0x0069EAFA jumps past the call at 0x0069EB16): with it clear the look-at holds whatever its death, distance, aim or
    /// mode, a far aimed one not snapped and a returning one not eased to neutral.
    #[test]
    fn update_look_at_0x0069eaf0_with_the_byte_clear_runs_nothing() {
        for dead in [false, true] {
            for far in [false, true] {
                for aimed in [false, true] {
                    for returning in [false, true] {
                        assert_eq!(
                            update_look_at(false, dead, far, aimed, returning),
                            LookStep::Hold,
                            "dead {dead} far {far} aimed {aimed} returning {returning}"
                        );
                    }
                }
            }
        }
    }

    /// `CCCreature::UpdateLookAt` (0x0069EAF0) with the byte set runs `LookAt::Update` (0x006CAD80, the CALL at 0x0069EB16),
    /// whose head decides: a dead owner holds (0x006CADD3), a far one snaps when automatic and aimed and holds otherwise
    /// (0x006CADE8), a returning one goes toward neutral, and the rest runs.
    #[test]
    fn update_look_at_0x0069eaf0_with_the_byte_set_runs_the_look_at_update() {
        assert_eq!(update_look_at(true, true, false, false, true), LookStep::Hold, "dead");
        assert_eq!(
            update_look_at(true, true, true, true, false),
            LookStep::Hold,
            "dead before far"
        );
        assert_eq!(update_look_at(true, false, true, true, false), LookStep::Snap);
        assert_eq!(update_look_at(true, false, true, false, false), LookStep::Hold);
        assert_eq!(
            update_look_at(true, false, true, false, true),
            LookStep::Hold,
            "far before returning"
        );
        assert_eq!(update_look_at(true, false, false, false, true), LookStep::Neutral);
        assert_eq!(update_look_at(true, false, false, true, false), LookStep::Run);
        assert_eq!(update_look_at(true, false, false, false, false), LookStep::Run);
    }

    /// LookAt::Update 0x006CAD80: nothing runs for a creature that does not update (+0x76C, the caller 0x0069EAF0) or a dead owner
    /// (slot 0x1D0, the JNZ at 0x006CADD3), whatever else holds.
    #[test]
    fn look_at_update_0x006cad80_holds_for_no_update_or_a_dead_owner() {
        for far in [false, true] {
            for aimed in [false, true] {
                for returning in [false, true] {
                    assert_eq!(update_look_at(false, false, far, aimed, returning), LookStep::Hold);
                    assert_eq!(update_look_at(true, true, far, aimed, returning), LookStep::Hold);
                }
            }
        }
    }

    /// LookAt::Update 0x006CAD80: a far owner automatic and aimed is snapped ([`FAR_SNAP_SECONDS`], 0x006CAE0C) with its target
    /// cleared (`SetTargetPosition(0)` at 0x006CAE07); any other far owner is left. The cleared target is what the next near
    /// update's tail reads: with none found it draws nothing.
    #[test]
    fn look_at_update_0x006cad80_snaps_a_far_aimed_owner_and_clears_its_target() {
        assert_eq!(update_look_at(true, false, true, true, false), LookStep::Snap);
        assert_eq!(update_look_at(true, false, true, false, false), LookStep::Hold);
        assert_eq!(update_look_at(true, false, true, false, true), LookStep::Hold);
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut g = Glance::default();
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
        g.acquire(&mut aim, &mut parts, Some(Vec3::new(0.0, 3.0, 1.0)), &globals, &mut rng);
        assert!(aim.is_aimed());
        // The far frame: the target cleared and one apply of FAR_SNAP_SECONDS.
        aim.set_target_position(None);
        parts.apply(aim.recompute_target_rotation(), FAR_SNAP_SECONDS);
        assert_eq!(parts.head.angles(), (0.0, 0.0));
        let before = rng;
        assert_eq!(g.acquire(&mut aim, &mut parts, None, &globals, &mut rng), None);
        assert_eq!(rng, before, "no target had, none found: no draw");
    }

    /// LookAt::Update 0x006CAD80: a near returning owner skips the mode-1 block (0x006CAE34): no placement, decision or candidate,
    /// toward neutral; far, it is left.
    #[test]
    fn look_at_update_0x006cad80_eases_a_near_returning_owner_to_neutral() {
        assert_eq!(update_look_at(true, false, false, false, true), LookStep::Neutral);
        assert_eq!(update_look_at(true, false, true, false, true), LookStep::Hold);
    }

    /// LookAt::Update 0x006CAD80: the controlled creature's slot 3 is cleared (0x006CB083) and its countdown left, with no draw.
    #[test]
    fn look_at_update_0x006cad80_the_controlled_creature_has_no_glance() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let before = rng;
        let mut g = Glance {
            target: Some(7),
            next: 500,
            ..Glance::default()
        };
        g.decide(0.1, true, 7, &globals, &mut rng);
        assert_eq!((g.target, g.next), (None, 500));
        g.next = 0;
        g.decide(0.1, true, 7, &globals, &mut rng);
        assert_eq!((g.target, g.next), (None, 0));
        assert_eq!(rng, before);
    }

    /// LookAt::Update 0x006CAD80: a slot 3 holding someone other than the controlled creature counts nothing and decides nothing
    /// (0x006CAF34).
    #[test]
    fn look_at_update_0x006cad80_a_glance_at_someone_else_is_left() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let before = rng;
        for next in [500, 0] {
            let mut g = Glance {
                target: Some(9),
                next,
                ..Glance::default()
            };
            g.decide(0.1, false, 7, &globals, &mut rng);
            assert_eq!((g.target, g.next), (Some(9), next));
        }
        assert_eq!(rng, before);
    }

    /// LookAt::Update 0x006CAD80: above 0 the countdown drops by the float dt times the double 1000, truncated (0x006CAF44 to
    /// 0x006CAF54): 0.029 as a float is 0.0289999991..., so 28 ms (a float product would round to 29). No decision, no draw.
    #[test]
    fn look_at_update_0x006cad80_counts_the_glance_down_in_double() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let before = rng;
        let mut g = Glance {
            target: Some(7),
            next: 100,
            ..Glance::default()
        };
        g.decide(0.029, false, 7, &globals, &mut rng);
        assert_eq!((g.target, g.next), (Some(7), 72));
        let mut empty = Glance {
            next: 1,
            ..Glance::default()
        };
        empty.decide(0.029, false, 7, &globals, &mut rng);
        assert_eq!((empty.target, empty.next), (None, -27));
        assert_eq!(rng, before);
    }

    /// LookAt::Update 0x006CAD80: at 0 or below a roll below 100 of the shared stream decides, under trunc(global 2) to look at the
    /// controlled creature when not looking and under trunc(global 2) >> 1 to go on when looking, else slot 3 is cleared; the next
    /// countdown is drawn after the roll, below trunc(g1) - trunc(g0), plus trunc(g0) (0x006CAF5F to 0x006CB077).
    #[test]
    fn look_at_update_0x006cad80_decides_a_glance_from_two_draws() {
        let globals = Globals {
            min_time: 1500.7,
            max_time: 3999.9,
            percent_player: 71.5,
            ..Globals::shipped()
        };
        let mut rng = Randoms::default();
        let mut seen = [[false; 2]; 2];
        for i in 0..400 {
            let looking = i % 2 == 1;
            let mut g = Glance {
                target: looking.then_some(7),
                next: if i % 3 == 0 { -5 } else { 0 },
                ..Glance::default()
            };
            let mut expected = rng;
            let roll = expected.random_below(100) as i32;
            let next = expected.random_below(3999 - 1500) as i32 + 1500;
            let keep = if looking { roll < 71 >> 1 } else { roll < 71 };
            g.decide(0.016, false, 7, &globals, &mut rng);
            assert_eq!(rng, expected, "two draws of the shared stream");
            assert_eq!(g.target, keep.then_some(7), "roll {roll} looking {looking}");
            assert_eq!(g.next, next);
            seen[usize::from(looking)][usize::from(keep)] = true;
        }
        assert_eq!(seen, [[true; 2]; 2]);
    }

    /// LookAt::Update 0x006CAD80: the slots are tried in order and a failing one does not stop the search; a candidate at exactly
    /// its squared limit fails (strictly under, 0x006CB12A), one behind fails, and the next in front and near wins.
    #[test]
    fn look_at_update_0x006cad80_tries_every_slot_in_order() {
        let eye = Vec3::ZERO;
        let forward = Vec3::new(0.0, 1.0, 0.0);
        let limits = [4.0; 4];
        let slots = [
            Some(Vec3::new(0.0, 2.0, 0.0)),
            Some(Vec3::new(0.0, -1.0, 0.0)),
            Some(Vec3::new(0.0, 1.5, 0.0)),
            Some(Vec3::new(0.0, 1.0, 0.0)),
        ];
        assert_eq!(pick(eye, forward, slots, limits), Some(Vec3::new(0.0, 1.5, 0.0)));
        assert_eq!(pick(eye, forward, [slots[0], slots[1], None, None], limits), None);
    }

    /// LookAt::Update 0x006CAD80, the tail: an aim with no target that finds one draws g3 + (g4 - g3) * r from the look-at's own
    /// stream (0x006CB1C3 to 0x006CB252), the shared stream untouched, sets it on the parts, and the target is the aim's.
    #[test]
    fn look_at_update_0x006cad80_draws_the_look_multiplier_on_gaining_a_target() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut expected_rng = rng;
        let r = expected_rng.look_at_unit();
        let (least, most) = globals.look_speed;
        let k = (f64::from(least) + (f64::from(most) - f64::from(least)) * f64::from(r)) as f32;
        let mut g = Glance::default();
        let mut aim = Aim::default();
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
        let mut expected_parts = parts;
        expected_parts.set_turn_speed_multiplier(k);
        let there = Some(Vec3::new(0.0, 3.0, 1.0));
        assert_eq!(g.acquire(&mut aim, &mut parts, there, &globals, &mut rng), Some(k));
        assert_eq!(rng, expected_rng);
        assert_eq!(parts, expected_parts);
        assert_eq!(g.multiplier, k);
        assert!(aim.is_aimed());
    }

    /// LookAt::Update 0x006CAD80, the tail: an aim that had a target and finds none (as every update outside mode 1 does) draws
    /// g5 + (g6 - g5) * RandomUnitFloat of the shared stream (0x006CB282 to 0x006CB2E7) and sets it on the parts; no change in
    /// having one draws nothing.
    #[test]
    fn look_at_update_0x006cad80_draws_the_away_multiplier_on_losing_a_target() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut g = Glance::default();
        let mut aim = Aim {
            mode: Mode::Returning,
            ..Aim::default()
        };
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
        aim.set_target_position(Some(Vec3::new(0.0, 3.0, 1.0)));
        let mut expected_rng = rng;
        let r = expected_rng.random_unit_float();
        let (least, most) = globals.away_speed;
        let k = (f64::from(least) + (f64::from(most) - f64::from(least)) * f64::from(r)) as f32;
        let mut expected_parts = parts;
        expected_parts.set_turn_speed_multiplier(k);
        assert_eq!(g.acquire(&mut aim, &mut parts, None, &globals, &mut rng), Some(k));
        assert_eq!(rng, expected_rng);
        assert_eq!(parts, expected_parts);
        assert!(!aim.is_aimed());
        let before = (rng, parts);
        assert_eq!(g.acquire(&mut aim, &mut parts, None, &globals, &mut rng), None);
        assert_eq!((rng, parts), before);
        aim.set_target_position(Some(Vec3::new(0.0, 3.0, 1.0)));
        let before = (rng, parts);
        assert_eq!(
            g.acquire(&mut aim, &mut parts, Some(Vec3::new(1.0, 3.0, 1.0)), &globals, &mut rng),
            None
        );
        assert_eq!((rng, parts), before);
    }

    /// LookAt::Update 0x006CAD80, the tail: both multipliers are the float globals and the float unit carried in double (the
    /// `FSTP double` at 0x006CB229 and 0x006CB2BE) and rounded to a float once (0x006CB247, 0x006CB2DC), draw after draw, each
    /// from its own stream: gaining draws the look-at's alone, losing the shared one alone.
    #[test]
    fn look_at_update_0x006cad80_carries_the_multiplier_in_double() {
        let globals = Globals {
            look_speed: (0.7, 1.3),
            away_speed: (0.3, 0.9),
            ..Globals::shipped()
        };
        let between = |(least, most): (f32, f32), unit: f32| {
            (f64::from(least) + (f64::from(most) - f64::from(least)) * f64::from(unit)) as f32
        };
        let mut rng = Randoms::default();
        let mut g = Glance::default();
        let mut aim = Aim::default();
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
        let there = Some(Vec3::new(0.0, 3.0, 1.0));
        for _ in 0..300 {
            let mut expected = rng;
            let look = between(globals.look_speed, expected.look_at_unit());
            assert_eq!(g.acquire(&mut aim, &mut parts, there, &globals, &mut rng), Some(look));
            assert_eq!(rng, expected, "the look-at's stream alone");
            let away = between(globals.away_speed, expected.random_unit_float());
            assert_eq!(g.acquire(&mut aim, &mut parts, None, &globals, &mut rng), Some(away));
            assert_eq!(rng, expected, "the shared stream alone");
            assert_eq!(g.multiplier, away);
        }
    }

    /// LookAt::Update 0x006CAD80, the tail: `SetTargetPosition(found, place)` (0x006CB2FC) sets the aim's target, which the automatic
    /// aim then turns toward, or clears it, the aim then the neutral.
    #[test]
    fn look_at_update_0x006cad80_hands_the_target_to_the_aim() {
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut g = Glance::default();
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
        g.acquire(
            &mut aim,
            &mut parts,
            Some(Vec3::new(-3.0, 3.0, 0.0)),
            &globals,
            &mut rng,
        );
        assert!(aim.is_aimed());
        assert_ne!(aim.recompute_target_rotation(), Quat::IDENTITY, "aimed off to the side");
        g.acquire(&mut aim, &mut parts, None, &globals, &mut rng);
        assert!(!aim.is_aimed());
        assert_eq!(aim.recompute_target_rotation(), Quat::IDENTITY, "the neutral");
    }
}

#[cfg(test)]
// The look-at's contracts, through core's public API. Each test is named for the exe function whose behaviour it holds.
mod look_at_tests {
    use crate::game::combat::projectile::Flying;
    use crate::game::effects::projectiles::Projectile;
    use crate::game::party::selection::current_area;
    use crate::math::Quat;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    use super::tests::{EYE_TARGET, HEAD, placed_at, yaw_degrees};
    use crate::animation::look_at::{
        AIM_LIMIT_DEGREES, Aim, AimInfo, AttackSlot, Controller, EyePlacement, FRAME_SECONDS, Globals, Mode, ModelPose,
        PartConfig, Parts, Pose, RESET_TO_NEUTRAL_DT, RETURN_DONE_ABOVE, RETURN_DONE_W_MAX, RETURN_DONE_W_MIN, RawRow,
        SNAP_STEP, WRITE_THRESHOLD, Which, attack_slot, clamp_degrees, eyes_of, get_model_placement, limit_target,
        model_eye_placement, model_eye_rotation, model_level_at_most_2_or_null, normalized_to_clip_time,
        object_eye_placement, pick, set_target_slot, start_clips_sweep_length, turn_of, yaw_pitch,
    };

    fn pose(ids: &[i32]) -> ModelPose {
        ModelPose {
            hooks: ids
                .iter()
                .map(|&i| (i, Vec3::new(i as f32, 0.0, 1.7), Quat::IDENTITY))
                .collect(),
            turn: Quat::IDENTITY,
        }
    }

    /// Lod::IsModelLevelAtMost2OrNull 0x007C4970: a far-LOD creature (level above 2) skips the look-at; no object and a model not made
    /// run it.
    #[test]
    fn lod_is_model_level_at_most_2_or_null_0x007c4970() {
        assert!(model_level_at_most_2_or_null(None));
        assert!(model_level_at_most_2_or_null(Some(-1)));
        assert!(model_level_at_most_2_or_null(Some(2)));
        assert!(!model_level_at_most_2_or_null(Some(3)));
    }

    /// `RecomputeTargetRotation` (0x006CA250): a look-at not in automatic mode (+0xDC not 1, 0x006CA25C) aims at the identity
    /// (`UnitW`, 0x006CA415), whatever its target and neutral.
    #[test]
    fn look_at_recompute_target_rotation_0x006ca250_is_the_identity_out_of_automatic() {
        for mode in [Mode::Off, Mode::Returning] {
            let mut aim = Aim { mode, ..Aim::default() };
            aim.set_neutral_offset(30.0, 10.0);
            aim.set_eye_placement(Some(Vec3::ZERO), Some(Quat::from_yaw_pitch_roll(20.0, 0.0, 0.0)), None);
            aim.set_target_position(Some(EYE_TARGET));
            assert_eq!(aim.recompute_target_rotation(), Quat::IDENTITY, "{mode:?}");
        }
    }

    /// `RecomputeTargetRotation` (0x006CA250): an automatic look-at with no target (+0x130 = 0) aims at its neutral (+0x134,
    /// 0x006CA3D8), as it is, not turned by the reference.
    #[test]
    fn look_at_recompute_target_rotation_0x006ca250_is_the_neutral_with_no_target() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_neutral_offset(30.0, 10.0);
        aim.set_eye_placement(
            Some(Vec3::new(1.0, 1.0, 0.0)),
            Some(Quat::from_yaw_pitch_roll(20.0, 0.0, 0.0)),
            Some(Quat::from_yaw_pitch_roll(0.0, 5.0, 0.0)),
        );
        aim.set_target_position(None);
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(30.0, 10.0, 0.0)
        );
    }

    /// `RecomputeTargetRotation` (0x006CA250): with a target, the direction from the eyes to it as `FromYawPitchRoll(ToAngle,
    /// Elevation, 0)`, left-multiplied by the conjugate of the reference (`Multiply` 0x004CB640 at 0x006CA2E6, the conjugate
    /// first) and normalized (0x006CA310), then its yaw and pitch made a turn again.
    #[test]
    fn look_at_recompute_target_rotation_0x006ca250_takes_the_reference_on_the_left() {
        let reference = Quat::from_yaw_pitch_roll(40.0, 25.0, 10.0);
        let (eye, target) = (Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 6.0, 2.0));
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_eye_placement(Some(eye), Some(reference), Some(Quat::IDENTITY));
        aim.set_target_position(Some(target));
        let d = (target - eye).normalized();
        let toward = Quat::from_yaw_pitch_roll(d.to_angle(), d.elevation(), 0.0);
        let again = |q: Quat| Quat::from_yaw_pitch_roll(q.yaw(), q.pitch(), 0.0);
        let got = aim.recompute_target_rotation();
        assert_eq!(got, again((reference.conjugate() * toward).normalize()));
        assert_ne!(
            got,
            again((toward * reference.conjugate()).normalize()),
            "the conjugate on the left"
        );
        assert_ne!(
            got,
            again((reference * toward).normalize()),
            "the conjugate, not the reference"
        );
        // From the eyes, not the origin.
        let o = target.normalized();
        assert_ne!(
            got,
            again((reference.conjugate() * Quat::from_yaw_pitch_roll(o.to_angle(), o.elevation(), 0.0)).normalize())
        );
    }

    /// `RecomputeTargetRotation` (0x006CA250) clears the rebuild byte on every path (+0x144 = 0 at 0x006CA3CB, 0x006CA408,
    /// 0x006CA43E): with a target, with none, and out of automatic.
    #[test]
    fn look_at_recompute_target_rotation_0x006ca250_clears_the_rebuild_flag() {
        for (mode, target) in [
            (Mode::Automatic, Some(EYE_TARGET)),
            (Mode::Automatic, None),
            (Mode::Off, Some(EYE_TARGET)),
            (Mode::Returning, None),
        ] {
            let mut aim = Aim { mode, ..Aim::default() };
            aim.set_target_position(target);
            assert!(aim.is_dirty());
            aim.recompute_target_rotation();
            assert!(!aim.is_dirty(), "{mode:?} {target:?}");
        }
    }

    /// `RecomputeTargetRotation` (0x006CA250): a target behind the eyes gives a yaw past 90 degrees, held to 90 (the floats at
    /// 0x00B10B8C and 0x00B00618) on the side it lies, and the aim is that held yaw and the pitch with no roll.
    #[test]
    fn look_at_recompute_target_rotation_0x006ca250_holds_a_target_behind_to_ninety() {
        for (x, held) in [(-1.0, AIM_LIMIT_DEGREES), (1.0, -AIM_LIMIT_DEGREES)] {
            let target = Vec3::new(x, -2.0, 1.0);
            let mut aim = placed_at(target, Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
            let d = target.normalized();
            assert!(d.to_angle().abs() > AIM_LIMIT_DEGREES);
            let toward = Quat::from_yaw_pitch_roll(d.to_angle(), d.elevation(), 0.0).normalize();
            let got = aim.recompute_target_rotation();
            assert_eq!(got, Quat::from_yaw_pitch_roll(held, toward.pitch(), 0.0));
        }
        // A pitch past 90 cannot come out of `Pitch`; one at it (straight up) is held to it.
        let mut up = placed_at(Vec3::new(0.0, 0.0, 5.0), Vec3::ZERO, Quat::IDENTITY, Quat::IDENTITY);
        let (_, pitch) = yaw_pitch(up.recompute_target_rotation());
        assert!(
            (pitch.to_degrees() - AIM_LIMIT_DEGREES).abs() < 1e-3,
            "{}",
            pitch.to_degrees()
        );
    }

    /// `RecomputeTargetRotation` (0x006CA250): a NaN yaw or pitch is held to -90 (the unordered compare takes the at-or-under
    /// branch, `TEST AH, 0x41` at 0x006CA340 and 0x006CA368), so a target with a NaN aims at yaw -90 and pitch -90.
    #[test]
    fn look_at_recompute_target_rotation_0x006ca250_holds_a_nan_to_minus_ninety() {
        assert_eq!(clamp_degrees(f32::NAN), -AIM_LIMIT_DEGREES);
        let mut aim = placed_at(
            Vec3::new(f32::NAN, 1.0, 0.0),
            Vec3::ZERO,
            Quat::IDENTITY,
            Quat::IDENTITY,
        );
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::from_yaw_pitch_roll(-AIM_LIMIT_DEGREES, -AIM_LIMIT_DEGREES, 0.0)
        );
    }

    /// LookAt::RecomputeTargetRotation 0x006CA250: a target within a millimetre of the eyes is aimed at along (1, 0, 0), yaw -90.
    #[test]
    fn look_at_recompute_target_rotation_0x006ca250_aims_along_unit_x_at_the_eyes() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some(Vec3::ZERO));
        let (yaw, pitch) = yaw_pitch(aim.recompute_target_rotation());
        assert!((yaw + std::f32::consts::FRAC_PI_2).abs() < 1e-5 && pitch.abs() < 1e-5);
    }

    /// LookAt::RecomputeTargetRotation 0x006CA250: the yaw and pitch are held to [-90, 90] degrees, a NaN being -90 (0x006CA343).
    #[test]
    fn look_at_recompute_target_rotation_0x006ca250_holds_the_angles_to_ninety() {
        assert_eq!(clamp_degrees(f32::NAN), -90.0);
        assert_eq!(clamp_degrees(-95.0), -90.0);
        assert_eq!(clamp_degrees(95.0), 90.0);
        assert_eq!(clamp_degrees(12.0), 12.0);
    }

    /// LookAt::GetModelEyePlacement 0x006CA450: the eyes are hook 5, else 6, else 1; the hook `aimInfo` names is tried first; its point
    /// beats any model (0x006CA46C).
    #[test]
    fn look_at_get_model_eye_placement_0x006ca450_tries_the_hooks_in_order() {
        let at = |p: &ModelPose, aim: Option<&AimInfo>| model_eye_placement(Some(p), None, aim).map(|e| e.position);
        assert_eq!(at(&pose(&[1, 6, 5]), None), Some(Vec3::new(5.0, 0.0, 1.7)));
        assert_eq!(at(&pose(&[1, 6]), None), Some(Vec3::new(6.0, 0.0, 1.7)));
        assert_eq!(at(&pose(&[2]), None), None);
        let named = AimInfo { hook: 6, point: None };
        assert_eq!(at(&pose(&[1, 6, 5]), Some(&named)), Some(Vec3::new(6.0, 0.0, 1.7)));
        let point = AimInfo {
            hook: 6,
            point: Some(Vec3::new(3.0, 3.0, 3.0)),
        };
        assert_eq!(at(&pose(&[1, 6, 5]), Some(&point)), Some(Vec3::new(3.0, 3.0, 3.0)));
        assert_eq!(
            model_eye_placement(None, None, Some(&point)).map(|e| e.position),
            Some(Vec3::new(3.0, 3.0, 3.0))
        );
    }

    /// LookAt::GetModelEyePlacement 0x006CA450: from hook 5, with the body part off, the eye offset is
    /// conj(model) * ((hook * s_modelEyeRotation) * conj(head)); from another hook, none.
    #[test]
    fn look_at_get_model_eye_placement_0x006ca450_turns_the_offset_through_the_models_rotation() {
        let model = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let hook = Quat::from_yaw_pitch_roll(10.0, 20.0, 5.0);
        let posed = |id: i32| ModelPose {
            hooks: vec![(id, Vec3::new(1.0, 2.0, 3.0), hook)],
            turn: model,
        };
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0), Some(6.0), None]);
        // The head turned off neutral, so its conjugate is part of the offset (+0x78, 0x006CA5E9).
        parts.head.update(1.0, Quat::from_yaw_pitch_roll(20.0, 5.0, 0.0));
        let head = parts.head.current();
        assert_ne!(head, Quat::IDENTITY);
        let got = model_eye_placement(Some(&posed(5)), Some(&parts), None).unwrap();
        assert_eq!(got.rotation, Some(model));
        assert_eq!(got.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(
            got.up,
            Some(model.conjugate() * ((hook * model_eye_rotation()) * head.conjugate()))
        );
        assert_eq!(
            model_eye_placement(Some(&posed(6)), Some(&parts), None).unwrap().up,
            Some(Quat::IDENTITY)
        );
        assert_eq!(model_eye_rotation(), Quat::from_yaw_pitch_roll(-180.0, 0.0, -90.0));
    }

    /// LookAt::SetTargetSlot 0x006CA950: another object is stored as it is (0x006CA97C).
    #[test]
    fn look_at_set_target_slot_0x006ca950_stores_another_object() {
        assert_eq!(set_target_slot(7, 9), Some(9));
        assert_eq!(set_target_slot(9, 7), Some(7));
        assert_eq!(set_target_slot(7, 0), Some(0));
    }

    /// LookAt::SetTargetSlot 0x006CA950: the creature's own id is stored as -1, none (0x006CA961 to 0x006CA969).
    #[test]
    fn look_at_set_target_slot_0x006ca950_the_creature_itself_is_none() {
        assert_eq!(set_target_slot(7, 7), None);
        assert_eq!(set_target_slot(0, 0), None);
    }

    fn eye_pose(id: i32) -> ModelPose {
        ModelPose {
            hooks: vec![(id, Vec3::new(1.0, 2.0, 3.0), Quat::from_yaw_pitch_roll(10.0, 20.0, 5.0))],
            turn: Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0),
        }
    }

    fn eye_offset(p: &ModelPose, parts: &Parts) -> Quat {
        p.turn.conjugate() * ((p.hooks[0].2 * model_eye_rotation()) * parts.head.current().conjugate())
    }

    /// LookAt::GetModelEyePlacementThiscall 0x006CAAD0: the look-at it is called on (ECX, pushed at 0x006CAAE9) is the config the
    /// offset reads: with its body on and with clips, hook 5 gives no turn; with the body off, the turned offset.
    #[test]
    fn look_at_get_model_eye_placement_thiscall_0x006caad0_the_look_at_is_the_config() {
        let p = eye_pose(5);
        let body = Which::Body as usize;
        let mut on = Parts::new(PartConfig::shipped(), [None, None, Some(CLIP_SECONDS)]);
        on.switches.primary[body] = true;
        let mut off = on;
        off.switches.primary[body] = false;
        let up =
            |parts: &Parts| object_eye_placement(Some(&p), Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0), Some(parts), None).up;
        assert_eq!(up(&on), Some(Quat::IDENTITY));
        assert_eq!(up(&off), Some(eye_offset(&p, &off)));
        assert_ne!(up(&off), Some(Quat::IDENTITY));
    }

    /// LookAt::GetModelEyePlacementThiscall 0x006CAAD0: its answer is GetModelEyePlacement's for the same arguments (0x006CAAEA), as
    /// GetObjectEyePlacement (0x006CABF0) takes it where the model gives one.
    #[test]
    fn look_at_get_model_eye_placement_thiscall_0x006caad0_answers_what_the_model_gives() {
        let parts = Parts::new(PartConfig::shipped(), [None, None, None]);
        let facing = Vec3::new(0.0, 1.0, 0.0);
        let place = Vec3::new(9.0, 9.0, 9.0);
        for (p, aim) in [
            (eye_pose(5), None),
            (eye_pose(6), None),
            (eye_pose(1), Some(AimInfo { hook: 1, point: None })),
            (
                eye_pose(5),
                Some(AimInfo {
                    hook: 5,
                    point: Some(Vec3::new(4.0, 5.0, 6.0)),
                }),
            ),
        ] {
            let model = model_eye_placement(Some(&p), Some(&parts), aim.as_ref()).unwrap();
            assert_eq!(
                object_eye_placement(Some(&p), place, facing, Some(&parts), aim.as_ref()),
                model
            );
        }
        assert_eq!(model_eye_placement(Some(&eye_pose(2)), Some(&parts), None), None);
    }

    /// LookAt::GetModelEyePlacement 0x006CA450: an aim point is the whole answer, place only, with or without a model (0x006CA463).
    #[test]
    fn look_at_get_model_eye_placement_0x006ca450_an_aim_point_is_the_place_alone() {
        let aim = AimInfo {
            hook: 5,
            point: Some(Vec3::new(4.0, 5.0, 6.0)),
        };
        let parts = Parts::new(PartConfig::shipped(), [None, None, None]);
        let only = EyePlacement {
            position: Vec3::new(4.0, 5.0, 6.0),
            rotation: None,
            up: None,
        };
        assert_eq!(
            model_eye_placement(Some(&eye_pose(5)), Some(&parts), Some(&aim)),
            Some(only)
        );
        assert_eq!(model_eye_placement(None, None, Some(&aim)), Some(only));
    }

    /// LookAt::GetModelEyePlacement 0x006CA450: with no aim point and no model, none (0x006CA488).
    #[test]
    fn look_at_get_model_eye_placement_0x006ca450_no_model_is_none() {
        let named = AimInfo { hook: 5, point: None };
        assert_eq!(model_eye_placement(None, None, None), None);
        assert_eq!(model_eye_placement(None, None, Some(&named)), None);
    }

    /// LookAt::GetModelEyePlacement 0x006CA450: hook 5 named by `aimInfo` leaves the flag clear (0x006CA493, 0x006CA4AC), so its
    /// offset is no turn; found in the fallback, it is turned.
    #[test]
    fn look_at_get_model_eye_placement_0x006ca450_hook_5_named_gives_no_offset() {
        let parts = Parts::new(PartConfig::shipped(), [None, None, None]);
        let named = AimInfo { hook: 5, point: None };
        let p = eye_pose(5);
        assert_eq!(
            model_eye_placement(Some(&p), Some(&parts), Some(&named)).unwrap().up,
            Some(Quat::IDENTITY)
        );
        assert_eq!(
            model_eye_placement(Some(&p), Some(&parts), None).unwrap().up,
            Some(eye_offset(&p, &parts))
        );
        // A named hook the model lacks falls back to 5 and sets the flag.
        let missing = AimInfo { hook: 9, point: None };
        assert_eq!(
            model_eye_placement(Some(&p), Some(&parts), Some(&missing)).unwrap().up,
            Some(eye_offset(&p, &parts))
        );
    }

    /// LookAt::GetModelEyePlacement 0x006CA450: with no look-at config, the offset from hook 5 is no turn (0x006CA576).
    #[test]
    fn look_at_get_model_eye_placement_0x006ca450_no_config_gives_no_offset() {
        let got = model_eye_placement(Some(&eye_pose(5)), None, None).unwrap();
        assert_eq!(got.up, Some(Quat::IDENTITY));
        assert_eq!(got.rotation, Some(eye_pose(5).turn));
        assert_eq!(got.position, Vec3::new(1.0, 2.0, 3.0));
    }

    /// An actor's own place and orientation, unlike any model's.
    fn actor_at() -> (Vec3, Quat) {
        (Vec3::new(-4.0, 7.0, 0.5), Quat::from_yaw_pitch_roll(45.0, 15.0, -10.0))
    }

    /// Actor::GetModelPlacement 0x007D07A0: a model with an eye hook gives the whole placement (GetModelEyePlacement 0x006CA450
    /// true, the JNZ at 0x007D07E3 jumps past the GetPosition and GetOrientation calls to the return at 0x007D0846).
    #[test]
    fn actor_get_model_placement_0x007d07a0_a_model_with_an_eye_hook_gives_it_all() {
        let parts = Parts::new(PartConfig::shipped(), [None, None, None]);
        let (place, turn) = actor_at();
        for id in [5, 6, 1] {
            let p = eye_pose(id);
            let got = get_model_placement(Some(&p), Some(&parts), place, turn);
            assert_eq!(got.position, Vec3::new(1.0, 2.0, 3.0));
            assert_eq!(got.rotation, Some(p.turn));
            assert_eq!(Some(got), model_eye_placement(Some(&p), Some(&parts), None));
        }
    }

    /// Actor::GetModelPlacement 0x007D07A0: the model is asked with no aim (aimInfo 0, the PUSH at 0x007D07C6), so the hooks
    /// are tried 5, then 6, then 1.
    #[test]
    fn actor_get_model_placement_0x007d07a0_asks_the_hooks_with_no_aim() {
        let (place, turn) = actor_at();
        let at = |ids: &[i32]| get_model_placement(Some(&pose(ids)), None, place, turn).position;
        assert_eq!(at(&[1, 6, 5]), Vec3::new(5.0, 0.0, 1.7));
        assert_eq!(at(&[1, 6]), Vec3::new(6.0, 0.0, 1.7));
        assert_eq!(at(&[2, 1]), Vec3::new(1.0, 0.0, 1.7));
    }

    /// Actor::GetModelPlacement 0x007D07A0: with no model, or a model with none of hooks 5, 6 and 1, the eyes are the actor's
    /// own place (Actor::GetPosition 0x007CDD30, the call at 0x007D07F3).
    #[test]
    fn actor_get_model_placement_0x007d07a0_no_eye_hook_gives_the_actors_place() {
        let (place, turn) = actor_at();
        assert_eq!(get_model_placement(None, None, place, turn).position, place);
        assert_eq!(
            get_model_placement(Some(&pose(&[2, 3])), None, place, turn).position,
            place
        );
        assert_eq!(get_model_placement(Some(&pose(&[])), None, place, turn).position, place);
    }

    /// Actor::GetModelPlacement 0x007D07A0: the fallback orientation is the actor's whole quaternion (Actor::GetOrientation
    /// 0x007CDEA0 at 0x007D0809, its four floats copied 0x007D080E to 0x007D0821), its pitch and roll kept. It is not the
    /// facing's yaw that GetObjectEyePlacement (0x006CABF0) gives.
    #[test]
    fn actor_get_model_placement_0x007d07a0_no_eye_hook_gives_the_actors_whole_orientation() {
        let (place, turn) = actor_at();
        let got = get_model_placement(None, None, place, turn);
        assert_eq!(got.rotation, Some(turn));
        let facing = turn.rotate(Vec3::new(0.0, 1.0, 0.0));
        let flat = Vec3::new(facing.x, facing.y, 0.0);
        assert_ne!(object_eye_placement(None, place, flat, None, None).rotation, Some(turn));
    }

    /// Actor::GetModelPlacement 0x007D07A0: the fallback eye offset is `Vector4f::UnitW` (0x004CC020, at 0x007D082B), the
    /// identity (0, 0, 0, 1), whatever the parts.
    #[test]
    fn actor_get_model_placement_0x007d07a0_no_eye_hook_gives_no_offset_turn() {
        let (place, turn) = actor_at();
        let parts = Parts::new(PartConfig::shipped(), [Some(6.0), Some(6.0), None]);
        let got = get_model_placement(Some(&pose(&[2])), Some(&parts), place, turn);
        assert_eq!(got.up, Some(Quat::from_xyzw(0.0, 0.0, 0.0, 1.0)));
        assert_eq!(get_model_placement(None, None, place, turn).up, Some(Quat::IDENTITY));
    }

    /// Actor::GetModelPlacement 0x007D07A0: from hook 5, with the body part off, the offset is the model's turned one
    /// (GetModelEyePlacement 0x006CA450's outUp, passed through at 0x007D07CD). From hook 6, it is no turn.
    #[test]
    fn actor_get_model_placement_0x007d07a0_hook_5_gives_the_models_eye_offset() {
        let (place, turn) = actor_at();
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0), Some(6.0), None]);
        parts.head.update(1.0, Quat::from_yaw_pitch_roll(20.0, 5.0, 0.0));
        let five = eye_pose(5);
        let got = get_model_placement(Some(&five), Some(&parts), place, turn);
        assert_eq!(got.up, Some(eye_offset(&five, &parts)));
        assert_ne!(got.up, Some(Quat::IDENTITY));
        let six = get_model_placement(Some(&eye_pose(6)), Some(&parts), place, turn);
        assert_eq!(six.up, Some(Quat::IDENTITY));
    }

    /// Actor::GetModelPlacement 0x007D07A0: asked the place alone, as ActionHeadtracking::Update asks of the actor looked at (the
    /// call at 0x007D0E13, rotation and third null), it gives the same place: the model's eye hook, else the actor's own
    /// position (0x007D07F3), whatever the look-at's parts and the actor's orientation.
    #[test]
    fn actor_get_model_placement_0x007d07a0_the_place_alone_is_the_same_place() {
        let (place, turn) = actor_at();
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0), Some(6.0), None]);
        parts.head.update(1.0, Quat::from_yaw_pitch_roll(20.0, 5.0, 0.0));
        for p in [Some(eye_pose(5)), Some(eye_pose(6)), Some(pose(&[2])), None] {
            let whole = get_model_placement(p.as_ref(), Some(&parts), place, turn).position;
            assert_eq!(get_model_placement(p.as_ref(), None, place, turn).position, whole);
            assert_eq!(
                get_model_placement(p.as_ref(), None, place, Quat::IDENTITY).position,
                whole
            );
        }
        let hooked = get_model_placement(Some(&eye_pose(5)), None, place, turn).position;
        assert_eq!(hooked, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(
            get_model_placement(Some(&pose(&[2])), None, place, turn).position,
            place
        );
    }

    /// LookAt::GetModelEyePlacement 0x006CA450: the offset is no turn only where the body part is on in the set in use (+0xA, or
    /// +0xD while +0xE is set) and has its clips (+0xB4) (0x006CA57E to 0x006CA597).
    #[test]
    fn look_at_get_model_eye_placement_0x006ca450_a_body_on_with_clips_gives_no_offset() {
        let p = eye_pose(5);
        let up = |parts: &Parts| model_eye_placement(Some(&p), Some(parts), None).unwrap().up.unwrap();
        let with_clips = Parts::new(PartConfig::shipped(), [None, None, Some(6.0)]);
        let without = Parts::new(PartConfig::shipped(), [None, None, None]);
        let body = Which::Body as usize;

        // Body off in the primary set: turned, clips or not.
        assert_eq!(up(&with_clips), eye_offset(&p, &with_clips));
        // Body on in the primary set.
        let mut on = with_clips;
        on.switches.primary[body] = true;
        assert_eq!(up(&on), Quat::IDENTITY);
        let mut on_no_clips = without;
        on_no_clips.switches.primary[body] = true;
        assert_eq!(up(&on_no_clips), eye_offset(&p, &on_no_clips));

        // While loaded, the alternate set's byte is read, not the primary's.
        let mut loaded = on;
        loaded.switches.loaded = true;
        loaded.switches.alternate[body] = false;
        assert_eq!(up(&loaded), eye_offset(&p, &loaded));
        let mut loaded_on = with_clips;
        loaded_on.switches.loaded = true;
        loaded_on.switches.primary[body] = false;
        loaded_on.switches.alternate[body] = true;
        assert_eq!(up(&loaded_on), Quat::IDENTITY);
    }

    /// LookAt::GetObjectEyePlacement 0x006CABF0: with no model placement, the object's own place and the orientation of its facing,
    /// pitch included.
    #[test]
    fn look_at_get_object_eye_placement_0x006cabf0_falls_back_to_the_facing() {
        let tilted = Vec3::new(0.0, 1.0, 1.0).normalized();
        let eyes = object_eye_placement(None, Vec3::new(4.0, 5.0, 6.0), tilted, None, None);
        assert_eq!(eyes.position, Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(
            eyes.rotation,
            Some(Quat::from_yaw_pitch_roll(0.0, tilted.elevation(), 0.0))
        );
        assert_eq!(eyes.up, Some(Quat::IDENTITY));
    }

    /// Whether two quaternions agree to within float rounding, component by component.
    fn near(a: Quat, b: Quat) -> bool {
        [(a.x, b.x), (a.y, b.y), (a.z, b.z), (a.w, b.w)]
            .iter()
            .all(|(p, q)| (p - q).abs() < 1e-5)
    }

    /// LookAt::GetObjectEyePlacement 0x006CABF0: where the model gives a placement (the JNZ at 0x006CAC26), that is the answer, and
    /// none of the object's own place, facing or the identity up is used.
    #[test]
    fn look_at_get_object_eye_placement_0x006cabf0_takes_the_models_placement() {
        let parts = Parts::new(PartConfig::shipped(), [None, None, None]);
        let pose = eye_pose(6);
        let eyes = object_eye_placement(
            Some(&pose),
            Vec3::new(40.0, 50.0, 60.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Some(&parts),
            None,
        );
        assert_eq!(eyes.position, Vec3::new(1.0, 2.0, 3.0), "the hook's place");
        assert_eq!(eyes.rotation, Some(pose.turn), "the model's rotation");
        assert_eq!(eyes.up, Some(Quat::IDENTITY), "hook 6: no turn");
    }

    /// LookAt::GetObjectEyePlacement 0x006CABF0: an aim point answers first through the model call (GetModelEyePlacement 0x006CA450,
    /// 0x006CA46C), with or without a model: the position is the point, the rotation and up not written.
    #[test]
    fn look_at_get_object_eye_placement_0x006cabf0_answers_an_aim_point_first() {
        let point = Vec3::new(7.0, 8.0, 9.0);
        let aim = AimInfo {
            hook: 0,
            point: Some(point),
        };
        for pose in [None, Some(eye_pose(5))] {
            let eyes = object_eye_placement(
                pose.as_ref(),
                Vec3::new(40.0, 50.0, 60.0),
                Vec3::new(0.0, 1.0, 0.0),
                None,
                Some(&aim),
            );
            assert_eq!(eyes.position, point);
            assert_eq!(eyes.rotation, None);
            assert_eq!(eyes.up, None);
        }
    }

    /// LookAt::GetObjectEyePlacement 0x006CABF0: with no model placement (no model, or one with none of hooks 5, 6 and 1, the aim's
    /// own hook missing too) the position is the object's place (+0x120, 0x006CAC33).
    #[test]
    fn look_at_get_object_eye_placement_0x006cabf0_falls_back_to_the_objects_place() {
        let place = Vec3::new(40.0, 50.0, 60.0);
        let aim = AimInfo { hook: 3, point: None };
        for (pose, aim) in [(None, None), (Some(eye_pose(2)), None), (Some(eye_pose(2)), Some(aim))] {
            let eyes = object_eye_placement(pose.as_ref(), place, Vec3::new(0.0, 1.0, 0.0), None, aim.as_ref());
            assert_eq!(eyes.position, place);
        }
    }

    /// LookAt::GetObjectEyePlacement 0x006CABF0: with no model placement the rotation is `FromYawPitchRoll(ToAngle(facing),
    /// Elevation(facing), 0)` (0x006CAC41 to 0x006CAC9F): +y no turn, -x a yaw of 90 degrees, +y raised by 45 degrees a pitch of 45.
    #[test]
    fn look_at_get_object_eye_placement_0x006cabf0_turns_by_the_facing() {
        let rotation = |facing: Vec3| {
            object_eye_placement(None, Vec3::ZERO, facing, None, None)
                .rotation
                .unwrap()
        };
        assert!(near(rotation(Vec3::new(0.0, 1.0, 0.0)), Quat::IDENTITY));
        assert!(near(
            rotation(Vec3::new(-1.0, 0.0, 0.0)),
            Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0)
        ));
        assert!(near(
            rotation(Vec3::new(0.0, 1.0, 1.0).normalized()),
            Quat::from_yaw_pitch_roll(0.0, 45.0, 0.0)
        ));
        assert!(near(
            rotation(Vec3::new(-1.0, 0.0, 1.0).normalized()),
            Quat::from_yaw_pitch_roll(90.0, 45.0, 0.0)
        ));
    }

    /// LookAt::GetObjectEyePlacement 0x006CABF0: with no model placement the up is `Vector4f::UnitW` (0x006CACA6), the identity, even
    /// where the head is turned (the model's hook-5 offset is not taken).
    #[test]
    fn look_at_get_object_eye_placement_0x006cabf0_has_no_turn_without_a_model_placement() {
        let mut parts = Parts::new(PartConfig::shipped(), [Some(6.0); 3]);
        parts.apply(Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0), 10.0);
        assert_ne!(parts.head.current(), Quat::IDENTITY);
        for pose in [None, Some(eye_pose(2))] {
            let eyes = object_eye_placement(
                pose.as_ref(),
                Vec3::ZERO,
                Vec3::new(1.0, 1.0, 0.0).normalized(),
                Some(&parts),
                None,
            );
            assert_eq!(eyes.up, Some(Quat::IDENTITY));
        }
    }

    /// LookAt::FillAttackTargetSlot 0x006CACD0: a loaded projectile with a target (even one gone from the world, 0x006CAD05 tests only -1)
    /// fills the slot with it and its hook; one with none, the creature itself and the projectile's point.
    #[test]
    fn look_at_fill_attack_target_slot_0x006cacd0() {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let archer = world.add(ObjectType::Creature, "archer", "", area, Vec3::ZERO);
        let foe = world.add(ObjectType::Creature, "foe", "", area, Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(attack_slot(&world, archer).slot, None);
        world.creature_data_mut(archer).combat.set_attack_target(Some(foe));
        assert_eq!(attack_slot(&world, archer).slot, Some(foe));
        let arrow = world.add(ObjectType::Projectile, "", "", OBJECT_INVALID, Vec3::ZERO);
        let shot = |target| Projectile {
            kind: 1,
            point: Vec3::new(7.0, 7.0, 1.0),
            target,
            crust: 0,
            hook: 6,
            wide_angle: false,
            event_target: OBJECT_INVALID,
            owner: OBJECT_INVALID,
            base_item: 0,
            phase: crate::game::effects::projectiles::Phase::Held,
            impact: None,
            flight: None,
            flying: Flying::new(Vec3::ZERO),
            hits: Vec::new(),
            last: 0.0,
            ..Default::default()
        };
        world.insert_part(arrow, shot(OBJECT_INVALID));
        world
            .loaded_shots_mut(archer)
            .unwrap()
            .on_anim_event_projectile_load(arrow);
        let point = attack_slot(&world, archer);
        assert_eq!(
            (point.slot, point.aim.point),
            (Some(archer), Some(Vec3::new(7.0, 7.0, 1.0)))
        );
        world.insert_part(arrow, shot(foe));
        let object = attack_slot(&world, archer);
        assert_eq!((object.slot, object.aim.hook, object.aim.point), (Some(foe), 6, None));
        world.insert_part(arrow, shot(4_000));
        assert_eq!(attack_slot(&world, archer).slot, Some(4_000));
        assert_eq!(eyes_of(&world, foe, None), Some(Vec3::new(5.0, 0.0, 0.0)));
    }

    /// A projectile aimed at `target`, its crust hook `hook`, its destination `point`.
    fn aimed_shot(target: u32, hook: u32, point: Vec3) -> Projectile {
        Projectile {
            kind: 1,
            point,
            target,
            crust: 0,
            hook,
            wide_angle: false,
            event_target: OBJECT_INVALID,
            owner: OBJECT_INVALID,
            base_item: 0,
            phase: crate::game::effects::projectiles::Phase::Held,
            impact: None,
            flight: None,
            flying: Flying::new(Vec3::ZERO),
            hits: Vec::new(),
            last: 0.0,
            ..Default::default()
        }
    }

    /// A world with an archer whose combat target is a foe: (world, archer, foe).
    fn archer_with_foe() -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let archer = world.add(ObjectType::Creature, "archer", "", area, Vec3::ZERO);
        let foe = world.add(ObjectType::Creature, "foe", "", area, Vec3::new(5.0, 0.0, 0.0));
        world.creature_data_mut(archer).combat.set_attack_target(Some(foe));
        (world, archer, foe)
    }

    /// Puts `shot` in the world and loads it on the archer's queue; answers its id.
    fn load(world: &mut World, archer: u32, shot: Projectile) -> u32 {
        let arrow = world.add(ObjectType::Projectile, "", "", OBJECT_INVALID, Vec3::ZERO);
        world.insert_part(arrow, shot);
        world
            .loaded_shots_mut(archer)
            .unwrap()
            .on_anim_event_projectile_load(arrow);
        arrow
    }

    /// LookAt::FillAttackTargetSlot 0x006CACD0: with no live front projectile (GetProjectileById null, the JZ at 0x006CAD03) the slot is
    /// the combat target (0x006CACDF) and the aim info is the caller's, hook 0 and no point. A queue whose front is no projectile is the same.
    #[test]
    fn look_at_fill_attack_target_slot_0x006cacd0_is_the_combat_target_without_a_shot() {
        let (mut world, archer, foe) = archer_with_foe();
        assert_eq!(
            attack_slot(&world, archer),
            AttackSlot {
                slot: Some(foe),
                aim: AimInfo::default()
            }
        );
        world
            .loaded_shots_mut(archer)
            .unwrap()
            .on_anim_event_projectile_load(9_999);
        assert_eq!(
            attack_slot(&world, archer),
            AttackSlot {
                slot: Some(foe),
                aim: AimInfo::default()
            }
        );
    }

    /// LookAt::FillAttackTargetSlot 0x006CACD0: a front projectile with a target puts that target in the slot (0x006CAD20), over the
    /// combat target, and its hook (+0x4A8) in the aim info (0x006CAD18), with no point.
    #[test]
    fn look_at_fill_attack_target_slot_0x006cacd0_takes_a_shots_target_and_hook() {
        let (mut world, archer, _foe) = archer_with_foe();
        let other = world.add(ObjectType::Creature, "other", "", world.module(), Vec3::ZERO);
        load(&mut world, archer, aimed_shot(other, 6, Vec3::new(7.0, 7.0, 1.0)));
        assert_eq!(
            attack_slot(&world, archer),
            AttackSlot {
                slot: Some(other),
                aim: AimInfo { hook: 6, point: None }
            }
        );
    }

    /// LookAt::FillAttackTargetSlot 0x006CACD0: only -1 is tested (0x006CAD05), so a target id that is in no world fills the slot.
    #[test]
    fn look_at_fill_attack_target_slot_0x006cacd0_keeps_a_target_gone_from_the_world() {
        let (mut world, archer, _foe) = archer_with_foe();
        load(&mut world, archer, aimed_shot(4_000, 5, Vec3::ZERO));
        assert!(world.get(4_000).is_none());
        let filled = attack_slot(&world, archer);
        assert_eq!(filled.slot, Some(4_000));
        assert_eq!(filled.aim.hook, 5);
    }

    /// LookAt::FillAttackTargetSlot 0x006CACD0: a front projectile with no target puts its destination (+0x4E0) in the aim info's point
    /// and the creature's own id in the slot (0x006CAD63); the hook stays the caller's 0, whatever the projectile's.
    #[test]
    fn look_at_fill_attack_target_slot_0x006cacd0_aims_a_targetless_shot_at_its_point() {
        let (mut world, archer, _foe) = archer_with_foe();
        let point = Vec3::new(7.0, 8.0, 1.0);
        load(&mut world, archer, aimed_shot(OBJECT_INVALID, 6, point));
        assert_eq!(
            attack_slot(&world, archer),
            AttackSlot {
                slot: Some(archer),
                aim: AimInfo {
                    hook: 0,
                    point: Some(point)
                }
            }
        );
    }

    /// LookAt::Update 0x006CAD80: every candidate's eyes are asked with the aim info `FillAttackTargetSlot` filled (0x006CB0A5, the
    /// `GetObjectEyePlacement` at 0x006CB116): a shot with no target makes slot 0 the creature itself, whose eyes are then the
    /// shot's point, and every other candidate's too; with no point a candidate's eyes are its own.
    #[test]
    fn look_at_update_0x006cad80_asks_every_candidates_eyes_with_the_aim_info() {
        let (mut world, archer, foe) = archer_with_foe();
        assert_eq!(
            eyes_of(&world, foe, Some(&attack_slot(&world, archer).aim)),
            Some(Vec3::new(5.0, 0.0, 0.0))
        );
        let point = Vec3::new(7.0, 8.0, 1.0);
        load(&mut world, archer, aimed_shot(OBJECT_INVALID, 0, point));
        let filled = attack_slot(&world, archer);
        assert_eq!(filled.slot, Some(archer));
        assert_eq!(eyes_of(&world, archer, Some(&filled.aim)), Some(point));
        assert_eq!(eyes_of(&world, foe, Some(&filled.aim)), Some(point));
    }

    /// LookAt::FillAttackTargetSlot 0x006CACD0: only the queue's front decides (`std::list::front`, 0x006CACEC): a second shot loaded
    /// after it is not looked at.
    #[test]
    fn look_at_fill_attack_target_slot_0x006cacd0_reads_the_front_shot_alone() {
        let (mut world, archer, _foe) = archer_with_foe();
        let point = Vec3::new(1.0, 2.0, 3.0);
        load(&mut world, archer, aimed_shot(OBJECT_INVALID, 0, point));
        let other = world.add(ObjectType::Creature, "other", "", world.module(), Vec3::ZERO);
        load(&mut world, archer, aimed_shot(other, 6, Vec3::ZERO));
        assert_eq!(
            attack_slot(&world, archer),
            AttackSlot {
                slot: Some(archer),
                aim: AimInfo {
                    hook: 0,
                    point: Some(point)
                }
            }
        );
    }

    /// LookAt::Update 0x006CAD80: a candidate is chosen when under its squared limit and in front: the dot of the forward and the unit
    /// direction above 0 (0x006CB0A8), a direction under a millimetre being (1, 0, 0).
    #[test]
    fn look_at_update_0x006cad80_picks_the_first_candidate_in_front_and_in_range() {
        let eye = Vec3::new(0.0, 0.0, 1.6);
        let ahead = Vec3::new(0.0, 1.0, 0.0);
        let limits = Globals::shipped().slot_limits();
        let found = pick(
            eye,
            ahead,
            [
                None,
                Some(Vec3::new(0.0, -2.0, 1.6)),
                None,
                Some(Vec3::new(0.0, 3.0, 1.6)),
            ],
            limits,
        );
        assert_eq!(found, Some(Vec3::new(0.0, 3.0, 1.6)));
        assert!(pick(eye, ahead, [None, None, None, Some(Vec3::new(0.0, 6.0, 1.6))], limits).is_none());
        assert!(
            pick(eye, ahead, [Some(Vec3::new(-3.0, 0.0, 1.6)), None, None, None], limits).is_none(),
            "dot 0 is not in front"
        );
        assert!(pick(eye, Vec3::new(1.0, 0.0, 0.0), [Some(eye), None, None, None], limits).is_some());
    }

    /// LookAt::Update 0x006CAD80: the forward the candidates are tested against is (0, 1, 0) turned by orientation * eye offset; a kept
    /// offset is none there.
    #[test]
    fn look_at_update_0x006cad80_forwards_orientation_times_offset() {
        let mut aim = Aim::default();
        let orientation = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0);
        let offset = Quat::from_yaw_pitch_roll(0.0, 90.0, 0.0);
        assert_eq!(
            aim.place(Vec3::ZERO, orientation, offset),
            (orientation * offset).rotate(Vec3::new(0.0, 1.0, 0.0))
        );
        aim.hold_clear_offset();
        assert_eq!(
            aim.place(Vec3::ZERO, orientation, offset),
            orientation.rotate(Vec3::new(0.0, 1.0, 0.0))
        );
    }

    /// CCModule::CurrentArea 0x005FE470: the switched-to character stage first, else the controlled creature's area.
    #[test]
    fn ccmodule_current_area_0x005fe470_answers_the_stage_while_it_is_switched_to() {
        let mut world = World::default();
        let hero = world.hero();
        let area = world.place(hero).unwrap().area;
        assert_eq!(current_area(&world), Some(area));
        let stage = world.add(ObjectType::Area, "char_stage", "char_stage", 0, Vec3::ZERO);
        world.module_lists_mut().stage_area = Some(stage);
        assert_eq!(current_area(&world), Some(stage));
        world.module_lists_mut().stage_area = None;
        assert_eq!(current_area(&world), Some(area));
    }

    /// LookAt::Disable 0x006C9E60: an automatic look-at (mode 1) goes to returning (mode 2, 0x006C9E69) with its aim dirty
    /// (+0x144, 0x006C9E73), so the aim it rebuilds is neutral, not the target's.
    #[test]
    fn look_at_disable_0x006c9e60_sends_an_automatic_look_at_back_to_neutral() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some(Vec3::new(5.0, 5.0, 0.0)));
        assert_ne!(aim.recompute_target_rotation(), Quat::IDENTITY, "aimed at the target");
        assert!(!aim.is_dirty());
        aim.disable();
        assert_eq!(aim.mode, Mode::Returning);
        assert!(aim.is_dirty());
        assert_eq!(
            aim.recompute_target_rotation(),
            Quat::IDENTITY,
            "a returning aim is neutral"
        );
    }

    /// LookAt::Disable 0x006C9E60: the test at 0x006C9E60 is only against 0, so a look-at already returning (mode 2) stays
    /// returning and has its aim marked dirty again.
    #[test]
    fn look_at_disable_0x006c9e60_marks_a_returning_look_at_dirty_again() {
        let mut aim = Aim {
            mode: Mode::Returning,
            ..Aim::default()
        };
        aim.recompute_target_rotation();
        assert!(!aim.is_dirty());
        aim.disable();
        assert_eq!(aim.mode, Mode::Returning);
        assert!(aim.is_dirty());
    }

    /// LookAt::Disable 0x006C9E60: a look-at that is off (mode 0) is left untouched: the JZ at 0x006C9E67 skips both writes,
    /// so it stays off and its aim is not marked dirty.
    #[test]
    fn look_at_disable_0x006c9e60_leaves_an_off_look_at_untouched() {
        let mut off = Aim::default();
        off.set_target_position(Some(Vec3::new(5.0, 5.0, 0.0)));
        off.recompute_target_rotation();
        assert!(!off.is_dirty());
        let before = off;
        off.disable();
        assert_eq!(off, before);
        assert_eq!(off.mode, Mode::Off);
        assert!(!off.is_dirty());
    }

    /// Fixture: a turn the parts do not make in a short frame.
    const BIG_TURN_DEGREES: f32 = 80.0;

    /// Fixture: a short frame, in seconds.
    const SHORT_FRAME: f32 = 0.01;

    /// Fixture: the clips' length in seconds.
    const CLIP_SECONDS: f32 = 6.0;

    /// Fixture: a frame long enough for every part to reach its target, in seconds.
    const LONG_FRAME: f32 = 10.0;

    /// LookAt::Apply 0x006CA990, tail 0x006CAA59: a returning look-at whose aim is neutral is off, and stays off.
    #[test]
    fn look_at_apply_0x006ca990_ends_returning_in_off() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.disable();
        aim.recompute_target_rotation();
        aim.finish_apply(Quat::IDENTITY);
        assert_eq!(aim.mode, Mode::Off);
        let mut automatic = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        automatic.finish_apply(Quat::IDENTITY);
        assert_eq!(automatic.mode, Mode::Automatic);
        // The tail tests what the parts left (x under 0.0001, w within 0.9999 and 1.0001, 0x006CAA75 and 0x006CAA8D), not the aim:
        // a returning look-at whose parts are still turned goes on.
        let mut returning = Aim {
            mode: Mode::Returning,
            ..Aim::default()
        };
        // A turn of 80 degrees, which the parts do not make in 0.01 s, so a rest is left.
        let turned = Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 0.0, 0.0);
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        let rest = parts.apply(turned, SHORT_FRAME);
        returning.finish_apply(rest);
        assert_eq!(returning.mode, Mode::Returning, "the parts have not reached the aim");
        returning.finish_apply(Quat {
            x: f32::NAN,
            ..Quat::IDENTITY
        });
        assert_eq!(returning.mode, Mode::Returning, "a NaN fails the compares");
    }

    /// LookAt::Enable 0x006CAB00: a look-at already in mode 1 is left as it is (0x006CAB0E), aim and parts alike.
    #[test]
    fn look_at_enable_0x006cab00_leaves_mode_1_as_it_is() {
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        parts.apply(Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 0.0, 0.0), SHORT_FRAME);
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some(Vec3::new(5.0, 5.0, 0.0)));
        let (aim_before, parts_before) = (aim, parts);
        aim.enable(&mut parts);
        assert_eq!(aim, aim_before);
        assert!(aim.is_dirty(), "not even the dirty aim is rebuilt");
        assert_eq!(parts, parts_before);
    }

    /// LookAt::Enable 0x006CAB00: off or returning, the mode becomes 1 and the aim is rebuilt as automatic mode makes it (0x006CAB18,
    /// 0x006CAB1E, then Apply's recompute): with no target, the neutral.
    #[test]
    fn look_at_enable_0x006cab00_turns_off_and_returning_to_automatic() {
        for mode in [Mode::Off, Mode::Returning] {
            let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
            let mut aim = Aim { mode, ..Aim::default() };
            aim.set_neutral_offset(10.0, 5.0);
            aim.enable(&mut parts);
            assert_eq!(aim.mode, Mode::Automatic);
            assert!(!aim.is_dirty());
            assert_eq!(
                aim.recompute_target_rotation(),
                Quat::from_yaw_pitch_roll(10.0, 5.0, 0.0)
            );
        }
    }

    /// LookAt::Enable 0x006CAB00: its Apply has a dt of 0 and no forced write (0x006CAB10 to 0x006CAB24): a part turned away from
    /// the new aim does not move, and its clips are not written again.
    #[test]
    fn look_at_enable_0x006cab00_applies_with_no_time() {
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        parts.apply(Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0), LONG_FRAME);
        let (head, pose) = (parts.head.current(), parts.head.pose());
        assert_ne!(head, Quat::IDENTITY);
        let mut aim = Aim::default();
        aim.enable(&mut parts);
        assert_eq!(parts.head.current(), head);
        assert_eq!(parts.head.pose(), pose);
    }

    /// LookAt::Enable 0x006CAB00: the three turn timers go to -1.0 after its Apply (0x006CAB29 to 0x006CAB35): a speed raised by a far
    /// target is forgotten, so a near target is then turned toward at the slow speed. Without the Enable the raised speed is kept.
    #[test]
    fn look_at_enable_0x006cab00_forgets_the_parts_turn_speeds() {
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        // Far: the head's speed rises toward its most.
        parts.apply(Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 0.0, 0.0), SHORT_FRAME);
        let mut kept = parts;
        let mut aim = Aim::default();
        aim.enable(&mut parts);
        // Near: back to where the head was, a couple of degrees off.
        let near = Quat::IDENTITY;
        let frame = SHORT_FRAME * 5.0;
        parts.apply(near, frame);
        kept.apply(near, frame);
        let (fresh, _) = parts.head.angles();
        let (fast, _) = kept.head.angles();
        assert!(fresh.abs() > fast.abs(), "fresh {fresh} kept {fast}");
    }

    /// Parts with all three clips and all three parts on in the primary set.
    fn all_on() -> Parts {
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        parts.switches.primary = [true; 3];
        parts
    }

    /// LookAt::Apply 0x006CA990: in mode 0 it returns at once (0x006CA996), so ResetToNeutralNoRestart's Apply on a look-at that is
    /// off leaves a turned part where it is; on any other mode it snaps it.
    #[test]
    fn look_at_apply_0x006ca990_does_nothing_in_mode_0() {
        let turned = Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 0.0, 0.0);
        let after = |mode| {
            let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
            parts.apply(turned, LONG_FRAME);
            let held = parts.head.current();
            assert_ne!(held, Quat::IDENTITY);
            let mut aim = Aim { mode, ..Aim::default() };
            aim.reset_to_neutral_no_restart(&mut parts);
            (held, parts.head.current(), parts.head.angles())
        };
        let (held, now, _) = after(Mode::Off);
        assert_eq!(now, held);
        let (_, _, angles) = after(Mode::Automatic);
        assert_eq!(angles, (0.0, 0.0));
    }

    /// LookAt::Apply 0x006CA990: a dirty aim is rebuilt before the parts are applied (0x006CA9B0 to 0x006CA9B9); a clean one keeps
    /// the rotation it holds.
    #[test]
    fn look_at_apply_0x006ca990_rebuilds_a_dirty_aim_only() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some(Vec3::new(5.0, 5.0, 0.0)));
        assert!(aim.is_dirty());
        let first = aim.recompute_target_rotation();
        assert!(!aim.is_dirty());
        assert_ne!(first, Quat::IDENTITY);
        assert_eq!(aim.recompute_target_rotation(), first);
        aim.set_target_position(Some(Vec3::new(-5.0, 5.0, 0.0)));
        assert!(aim.is_dirty());
        assert_ne!(aim.recompute_target_rotation(), first);
    }

    /// LookAt::Apply 0x006CA990: the body (0x006CAA19), then the head (0x006CAA37), then the eyes (0x006CAA54), each handed the
    /// running quaternion the one before updated: the target times the conjugate of where that part now is.
    #[test]
    fn look_at_apply_0x006ca990_runs_body_head_eyes_each_on_what_the_last_left() {
        let target = Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 20.0, 0.0);
        let mut parts = all_on();
        let mut by_hand = parts;
        let rest = parts.apply(target, SHORT_FRAME * 10.0);
        let mut left = target;
        for c in [&mut by_hand.body, &mut by_hand.head, &mut by_hand.eyes] {
            c.update(SHORT_FRAME * 10.0, left);
            left = left * c.current().conjugate();
        }
        assert_eq!(parts, by_hand);
        assert_eq!(rest, left);
        assert_ne!(parts.body.current(), Quat::IDENTITY);
    }

    /// LookAt::Apply 0x006CA990: the parts' switches are the set at +0xB while a shot is loaded (+0xE), else the set at +8; eyes, head,
    /// body in that order of bytes (0x006CA9C5 to 0x006CA9CE).
    #[test]
    fn look_at_apply_0x006ca990_reads_the_loaded_set_while_a_shot_is_loaded() {
        let target = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        parts.switches.primary = [false, true, false];
        parts.switches.alternate = [false, false, true];
        let mut unloaded = parts;
        unloaded.apply(target, LONG_FRAME);
        assert_eq!(unloaded.body.current(), Quat::IDENTITY);
        assert_ne!(unloaded.head.current(), Quat::IDENTITY);
        parts.switches.loaded = true;
        parts.apply(target, LONG_FRAME);
        assert_ne!(parts.body.current(), Quat::IDENTITY);
        assert_eq!(parts.head.current(), Quat::IDENTITY);
        assert_eq!(parts.eyes.current(), Quat::IDENTITY);
    }

    /// LookAt::Apply 0x006CA990 through ApplyPart 0x006CA150: a part that is off goes back to neutral; one off and at neutral hands
    /// the target on untouched.
    #[test]
    fn look_at_apply_0x006ca990_sends_a_part_that_is_off_to_neutral() {
        let target = Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0);
        // The body off, so the head is the first part on and takes the turn (a body that is on takes it first and leaves the
        // head none).
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        parts.switches.primary = [true, true, false];
        parts.apply(target, LONG_FRAME);
        assert_ne!(parts.head.current(), Quat::IDENTITY);
        parts.switches.primary[Which::Head as usize] = false;
        parts.apply(target, LONG_FRAME);
        assert_eq!(parts.head.angles(), (0.0, 0.0));
        let mut none = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        none.switches.primary = [false; 3];
        assert_eq!(none.apply(target, LONG_FRAME), target);
    }

    /// LookAt::Apply 0x006CA990, the tail (0x006CAA59 to 0x006CAAA7): returning ends in off when the leftover's x is under 0.0001 and
    /// its w between 0.9999 and 1.0001, each float compared with the double: an x of 0.0001 as a float is under the double 0.0001;
    /// x is signed, so a large negative x passes.
    #[test]
    fn look_at_apply_0x006ca990_ends_returning_at_a_leftover_near_neutral_in_double() {
        let ends = |x: f32, w: f32| {
            let mut aim = Aim {
                mode: Mode::Returning,
                ..Aim::default()
            };
            aim.finish_apply(Quat { x, w, ..Quat::IDENTITY });
            aim.mode == Mode::Off
        };
        assert!(ends(0.0, 1.0));
        assert!(
            ends(RETURN_DONE_ABOVE as f32, 1.0),
            "0.0001f32 is below the double 0.0001"
        );
        assert!(ends(-0.5, 1.0), "signed, not |x|");
        assert!(ends(0.0, 0.99995));
        assert!(ends(0.0, 1.00005));
        // The y and z are not tested.
        assert!(ends_with_yz());
        fn ends_with_yz() -> bool {
            let mut aim = Aim {
                mode: Mode::Returning,
                ..Aim::default()
            };
            aim.finish_apply(Quat {
                x: 0.0,
                y: 0.5,
                z: 0.5,
                w: 1.0,
            });
            aim.mode == Mode::Off
        }
    }

    /// LookAt::Apply 0x006CA990, the tail: an x at or over the bound, a w outside 0.9999 to 1.0001 (0.9999 and 1.0001 as floats
    /// are outside the doubles), or a NaN leaves a returning look-at as it is (0x006CAA75, 0x006CAA98, 0x006CAAA5).
    #[test]
    fn look_at_apply_0x006ca990_keeps_returning_off_neutral_or_nan() {
        let stays = |x: f32, w: f32| {
            let mut aim = Aim {
                mode: Mode::Returning,
                ..Aim::default()
            };
            aim.finish_apply(Quat { x, w, ..Quat::IDENTITY });
            aim.mode == Mode::Returning
        };
        assert!(stays(0.00011, 1.0));
        assert!(stays(0.0, 0.9998));
        assert!(stays(0.0, RETURN_DONE_W_MIN as f32));
        assert!(stays(0.0, RETURN_DONE_W_MAX as f32));
        assert!(stays(0.0, 1.0002));
        assert!(stays(f32::NAN, 1.0));
        assert!(stays(0.0, f32::NAN));
    }

    /// LookAt::Apply 0x006CA990: only mode 2 is ended by the tail (`CMP [ESI + 0xDC], 2` at 0x006CAA59); automatic stays automatic
    /// with the leftover at neutral.
    #[test]
    fn look_at_apply_0x006ca990_leaves_automatic_as_it_is() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.finish_apply(Quat::IDENTITY);
        assert_eq!(aim.mode, Mode::Automatic);
    }

    /// PartLookAtController::StartClips 0x007F5A20: the part has clips where the creature has its centre clip (HasAnimationById of
    /// the settings' first row alone, 0x007F5A9C, the byte stored at 0x007F5AA5), and the sweep is from that clip's length
    /// (GetNodeLengthById of the same row, 0x007F5AC8).
    #[test]
    fn start_clips_0x007f5a20_the_centre_clip_decides() {
        let cfg = PartConfig::shipped()[HEAD];
        let with = Controller::new(cfg, Some(6.0));
        assert!(with.has_clips());
        assert!(!Controller::new(cfg, None).has_clips());
        // The centre clip's 6 s is the sweep the clips' time runs over.
        assert_eq!(
            with.clip_time(),
            normalized_to_clip_time(start_clips_sweep_length(cfg.rows[0], 6.0), 0.5)
        );
        assert_eq!(
            start_clips_sweep_length(cfg.rows[0], 6.0),
            (6000.0 * crate::ai::ai_slice::SECONDS_PER_MS - f64::from(FRAME_SECONDS)) as f32
        );
    }

    /// PartLookAtController::StartClips 0x007F5A20: the sweep is the centre clip's whole milliseconds (truncated) times 0.001
    /// (0x00AE7118), less the frame (0x00B231B8), stored as a float once (0x007F5AEE).
    #[test]
    fn start_clips_0x007f5a20_the_sweep_is_whole_milliseconds_less_a_frame() {
        // 2.0009 s is 2000 ms: the part of a millisecond is dropped.
        assert_eq!(
            start_clips_sweep_length(4, 2.0009),
            (2000.0 * crate::ai::ai_slice::SECONDS_PER_MS - f64::from(FRAME_SECONDS)) as f32
        );
        assert_eq!(start_clips_sweep_length(4, 2.0009), start_clips_sweep_length(4, 2.0));
        for ms in [1000, 1234, 6000, 6667] {
            let seconds = ms as f32 / 1000.0 + 0.0004;
            assert_eq!(
                start_clips_sweep_length(4, seconds),
                (f64::from(ms) * crate::ai::ai_slice::SECONDS_PER_MS - f64::from(FRAME_SECONDS)) as f32,
                "{ms}"
            );
        }
        // The new part's clips run over that sweep.
        let c = Controller::new(PartConfig::shipped()[HEAD], Some(2.0009));
        assert_eq!(
            c.clip_time(),
            normalized_to_clip_time(start_clips_sweep_length(4, 2.0), 0.5)
        );
    }

    /// PartLookAtController::StartClips 0x007F5A20: one Update of dt 0 toward the part's own quaternion, the write forced
    /// (0x007F5B75): a pose held back by the threshold is written where the part is, and the part does not move.
    #[test]
    fn start_clips_0x007f5a20_writes_the_pose_where_the_part_stands() {
        let mut c = Controller::new(PartConfig::shipped()[HEAD], Some(6.0));
        let held = c.pose();
        // A thousandth of a degree: the time moves less than 0.0001 s, so the update writes nothing.
        c.update(10.0, turn_of((0.001f32.to_radians(), 0.0)));
        assert_eq!(c.pose(), held);
        let (yaw, pitch) = c.angles();
        c.start_clips();
        assert_ne!(c.pose().time, held.time, "the forced write");
        let (after_yaw, after_pitch) = c.angles();
        assert!((after_yaw - yaw).abs() < 1e-6 && (after_pitch - pitch).abs() < 1e-6);
    }

    /// PartLookAtController::StartClips 0x007F5A20: a part without its centre clip is not updated (the JZ at 0x007F5AB9): nothing
    /// is written and it stays at the identity.
    #[test]
    fn start_clips_0x007f5a20_a_part_without_clips_is_left() {
        let mut c = Controller::new(PartConfig::shipped()[HEAD], None);
        c.start_clips();
        assert_eq!(c.pose(), Pose::default());
        assert_eq!(c.current(), Quat::IDENTITY);
    }

    /// PartLookAtController::StartClips 0x007F5A20 from the constructor (0x007F5BC0): from the identity and an all-zero pose, a
    /// new part with clips is written at the centre, weights 1, 0, 0 and the time mid-sweep. LookAt::StartPartClips (0x006C9EF0)
    /// starts all three parts.
    #[test]
    fn start_clips_0x007f5a20_a_new_part_is_written_at_the_centre() {
        let cfg = PartConfig::shipped();
        let c = Controller::new(cfg[HEAD], Some(6.0));
        assert_eq!(c.pose().weights, [1.0, 0.0, 0.0]);
        assert_eq!(
            c.clip_time(),
            normalized_to_clip_time(start_clips_sweep_length(cfg[HEAD].rows[0], 6.0), 0.5)
        );
        // Each part turned a thousandth of a degree, too little to be written; StartPartClips writes all three.
        let mut parts = Parts::new(cfg, [Some(6.0); 3]);
        let small = turn_of((0.001f32.to_radians(), 0.0));
        for part in [&mut parts.eyes, &mut parts.head, &mut parts.body] {
            part.update(10.0, small);
        }
        let held = [parts.eyes.pose(), parts.head.pose(), parts.body.pose()];
        assert!(held.iter().all(|p| *p == c.pose()));
        parts.start_part_clips();
        for part in [&parts.eyes, &parts.head, &parts.body] {
            assert_ne!(part.pose().time, c.pose().time);
        }
    }

    /// PartLookAtController::PartLookAtController 0x007F5BC0: the speeds are the settings' own (+0x24 and +0x28 copied at
    /// 0x007F5C15 to 0x007F5C1E, the multiplier at +8 1.0): a far target is turned toward at the most speed, a near one at the
    /// least, as a part given a multiplier of 1 turns.
    #[test]
    fn part_look_at_controller_0x007f5bc0_turns_at_the_settings_speeds() {
        let cfg = config_of(10.0, 100.0);
        let far = turn_of((60f32.to_radians(), 0.0));
        let near = turn_of((5f32.to_radians(), 0.0));
        let mut c = Controller::new(cfg, Some(6.0));
        c.update(0.1, far);
        assert!((yaw_degrees(&c) - 10.0).abs() < 0.02, "{}", yaw_degrees(&c));
        let mut c = Controller::new(cfg, Some(6.0));
        c.update(0.1, near);
        assert!((yaw_degrees(&c) - 1.0).abs() < 0.01, "{}", yaw_degrees(&c));
        for target in [far, near] {
            let mut new = Controller::new(cfg, Some(6.0));
            let mut once = Controller::new(cfg, Some(6.0));
            once.set_turn_speed_multiplier(1.0);
            new.update(0.1, target);
            once.update(0.1, target);
            assert_eq!(new.current(), once.current());
        }
    }

    /// PartLookAtController::PartLookAtController 0x007F5BC0: the turn speed starts at -1 (0x007F5C21), no turn begun, so the
    /// first update's speed is the one its angle calls for, even the least.
    #[test]
    fn part_look_at_controller_0x007f5bc0_no_turn_is_begun() {
        let mut c = Controller::new(config_of(10.0, 100.0), Some(6.0));
        c.update(0.1, turn_of((2f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&c) - 1.0).abs() < 0.01, "{}", yaw_degrees(&c));
        // A speed of 0 is taken too: the part does not move.
        let mut still = Controller::new(config_of(0.0, 0.0), Some(6.0));
        still.update(0.1, turn_of((2f32.to_radians(), 0.0)));
        assert_eq!(still.current(), Quat::IDENTITY);
    }

    /// PartLookAtController::PartLookAtController 0x007F5BC0: the part stands at the identity (+0x24 to +0x30 = 0, 0, 0, 1,
    /// 0x007F5BF1 to 0x007F5BFC), with clips or without.
    #[test]
    fn part_look_at_controller_0x007f5bc0_stands_at_the_identity() {
        let cfg = PartConfig::shipped();
        for part in cfg {
            for clips in [Some(6.0), None] {
                let c = Controller::new(part, clips);
                assert_eq!(c.current(), Quat::IDENTITY);
                assert_eq!(c.angles(), (0.0, 0.0));
            }
        }
    }

    /// PartLookAtController::PartLookAtController 0x007F5BC0: with no owner (the JZ at 0x007F5C24) or no centre clip (StartClips'
    /// JZ at 0x007F5AB9) nothing is written: the pose stays all 0 (+0x34 to +0x40, 0x007F5C09 to 0x007F5C12) and the part has no
    /// clips.
    #[test]
    fn part_look_at_controller_0x007f5bc0_without_clips_writes_nothing() {
        for part in PartConfig::shipped() {
            let c = Controller::new(part, None);
            assert_eq!(c.pose(), Pose::default());
            assert_eq!(c.clip_time(), 0.0);
            assert!(!c.has_clips());
        }
        let parts = Parts::new(PartConfig::shipped(), [None; 3]);
        for part in [&parts.eyes, &parts.head, &parts.body] {
            assert_eq!(part.pose(), Pose::default());
        }
    }

    /// Fixture: a row with the range and limits of 90 degrees every way, the given speeds (degrees a second), a slow angle of
    /// 10 degrees and a fast one of 25.
    fn raw_row_of(min_speed: f32, max_speed: f32) -> RawRow {
        RawRow {
            rows: [1, 2, 3],
            min_yaw: -90.0,
            max_yaw: 90.0,
            min_pitch: -90.0,
            max_pitch: 90.0,
            min_speed,
            max_speed,
            slow_angle: 10.0,
            fast_angle: 25.0,
            max_allowed_yaw: 90.0,
            max_allowed_pitch: 90.0,
        }
    }

    /// Fixture: [`raw_row_of`] as a part's settings.
    fn config_of(min_speed: f32, max_speed: f32) -> PartConfig {
        PartConfig::from_row(raw_row_of(min_speed, max_speed))
    }

    /// Fixture: a part's settings with a yaw range from `min_yaw` to `max_yaw` degrees and 10 degrees a second at either speed.
    fn yaw_range_config(min_yaw: f32, max_yaw: f32) -> PartConfig {
        PartConfig::from_row(RawRow {
            min_yaw,
            max_yaw,
            ..raw_row_of(10.0, 10.0)
        })
    }

    /// PartLookAtController::Update 0x007F53E0: a part without its clips (+0x1C clear, 0x007F53F4) is put at the identity
    /// (UnitW, 0x007F53F6) and nothing else is done: no turn, no pose written.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_a_part_without_clips_stays_at_the_identity() {
        let mut c = Controller::new(PartConfig::shipped()[HEAD], None);
        for (dt, yaw) in [(0.1, 30.0_f32), (10.0, -20.0), (0.0, 5.0)] {
            c.update(dt, turn_of((yaw.to_radians(), 0.0)));
            assert_eq!(c.current(), Quat::IDENTITY);
            assert_eq!(c.pose(), Pose::default());
            assert!(!c.has_clips());
        }
    }

    /// PartLookAtController::Update 0x007F53E0: the target's limit is a * MaxAllowedYaw + (1 - a) * MaxAllowedPitch, a being |z|
    /// of the turn's axis (0x007F5456 to 0x007F54E9). A target past it (|w| below cos(limit / 2), 0x007F5528) is cut to that
    /// angle about its own axis with no roll; one inside is kept as it is.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_a_target_past_the_limit_is_cut_to_it() {
        // 45 degrees allowed about the vertical, 10 about a horizontal axis.
        let cfg = PartConfig::from_row(RawRow {
            max_allowed_yaw: 45.0,
            max_allowed_pitch: 10.0,
            ..raw_row_of(10.0, 10.0)
        });
        let yawed = limit_target(turn_of((80f32.to_radians(), 0.0)), &cfg);
        assert!(
            (yawed.yaw() - 45.0).abs() < 1e-2 && yawed.pitch().abs() < 1e-2,
            "{yawed:?}"
        );
        let pitched = limit_target(turn_of((0.0, 30f32.to_radians())), &cfg);
        assert!(
            (pitched.pitch() - 10.0).abs() < 1e-2 && pitched.yaw().abs() < 1e-2,
            "{pitched:?}"
        );
        // The other way round the limit is the same angle.
        let back = limit_target(turn_of((-80f32.to_radians(), 0.0)), &cfg);
        assert!((back.yaw() + 45.0).abs() < 1e-2, "{back:?}");
        for inside in [
            turn_of((40f32.to_radians(), 0.0)),
            turn_of((0.0, 8f32.to_radians())),
            Quat::IDENTITY,
        ] {
            assert_eq!(limit_target(inside, &cfg), inside);
        }
        // The controller turns toward the limited target: however long it has, it stops at the limit.
        let mut c = Controller::new(cfg, Some(6.0));
        c.update(100.0, turn_of((80f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&c) - 45.0).abs() < 1e-2, "{}", yaw_degrees(&c));
    }

    /// PartLookAtController::Update 0x007F53E0: the speed is min + (max - min) * f, f being 1 - (|dot| - cos_fast) /
    /// (cos_slow - cos_fast) held to 0..1 (0x007F55BA to 0x007F5606): the least speed nearer than the slow angle, the most
    /// beyond the fast one, between them in between.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_the_speed_blends_between_the_slow_and_fast_angles() {
        let cfg = config_of(10.0, 100.0);
        let turned = |target: Quat| {
            let mut c = Controller::new(cfg, Some(6.0));
            c.update(0.1, target);
            yaw_degrees(&c)
        };
        // 5 degrees off, inside the slow angle of 10: 10 degrees a second, 1 degree in 0.1 s.
        let near = turned(turn_of((5f32.to_radians(), 0.0)));
        assert!((near - 1.0).abs() < 0.01, "{near}");
        // 60 degrees off, past the fast angle of 25: 100 degrees a second.
        let far = turned(turn_of((60f32.to_radians(), 0.0)));
        assert!((far - 10.0).abs() < 0.02, "{far}");
        // 17.5 degrees off, between the two: the dot with the identity is the target's w.
        let target = turn_of((17.5f32.to_radians(), 0.0));
        let f = 1.0 - (target.w - cfg.cos_fast) / (cfg.cos_slow - cfg.cos_fast);
        assert!(f > 0.3 && f < 0.5, "{f}");
        let between = turned(target);
        assert!((between - (10.0 + 90.0 * f) * 0.1).abs() < 0.01, "{between} {f}");
    }

    /// PartLookAtController::Update 0x007F53E0: the speed is kept where the new one is below it (0x007F5611). A turn begun
    /// fast goes on at that speed though little is left, while a part that begins the same small turn goes at its slow speed.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_the_speed_only_rises_while_a_turn_lasts() {
        let cfg = config_of(10.0, 100.0);
        // Begun far off: 100 degrees a second, 10 degrees in 0.1 s.
        let mut fast = Controller::new(cfg, Some(6.0));
        fast.update(0.1, turn_of((60f32.to_radians(), 0.0)));
        let from = yaw_degrees(&fast);
        assert!((from - 10.0).abs() < 0.05, "{from}");
        // Then 2 degrees more: still 100 a second, so the step passes it and the part snaps there.
        fast.update(0.1, turn_of(((from + 2.0).to_radians(), 0.0)));
        assert!(
            (yaw_degrees(&fast) - (from + 2.0)).abs() < 0.01,
            "{}",
            yaw_degrees(&fast)
        );
        // The same 2 degrees from rest: 10 a second, 1 degree in 0.1 s.
        let mut rest = Controller::new(cfg, Some(6.0));
        rest.update(100.0, turn_of((from.to_radians(), 0.0)));
        rest.update(0.1, turn_of(((from + 2.0).to_radians(), 0.0)));
        assert!(
            (yaw_degrees(&rest) - (from + 1.0)).abs() < 0.01,
            "{}",
            yaw_degrees(&rest)
        );
    }

    /// PartLookAtController::Update 0x007F53E0: the part snaps to the target where the step is over a right angle (0x007F5637)
    /// or cos(step / 2) <= |dot| (0x007F5667), and the speed goes back to -1 (0x007F5726): the next turn begins from its own
    /// speed.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_a_step_reaching_the_target_snaps_and_forgets_the_speed() {
        // Two whole turns in one step: cos(step / 2) is 1, above any dot, so the right angle alone snaps it.
        let mut whole = Controller::new(config_of(100.0, 100.0), Some(6.0));
        whole.update(7.2, turn_of((30f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&whole) - 30.0).abs() < 1e-3, "{}", yaw_degrees(&whole));
        let mut c = Controller::new(config_of(10.0, 100.0), Some(6.0));
        // 20 degrees off: about 61 degrees a second, a step of about 25 degrees in 0.4 s, which reaches it.
        c.update(0.4, turn_of((20f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&c) - 20.0).abs() < 1e-3, "{}", yaw_degrees(&c));
        // A small turn next begins at the slow speed, 1 degree in 0.1 s; the speed kept would have snapped it there.
        c.update(0.1, turn_of((23f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&c) - 21.0).abs() < 0.01, "{}", yaw_degrees(&c));
    }

    /// PartLookAtController::Update 0x007F53E0 (0x007F5637): the snap compares the float step with the qword at 0x00AFFE90,
    /// 0x3FF921FB60000000, the float pi/2 widened: a step of exactly the float pi/2 is not over it and turns; the next float
    /// snaps.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_the_snap_step_is_the_float_right_angle() {
        assert_eq!(SNAP_STEP.to_bits(), 0x3FF9_21FB_6000_0000);
        let right = std::f32::consts::FRAC_PI_2;
        assert!(f64::from(right) <= SNAP_STEP);
        assert!(
            f64::from(right) > std::f64::consts::FRAC_PI_2,
            "the double right angle would have snapped it"
        );
        assert!(f64::from(f32::from_bits(right.to_bits() + 1)) > SNAP_STEP);
    }

    /// PartLookAtController::Update 0x007F53E0: a step short of the target turns by speed x dt about the cross of the two forward
    /// axes (0x007F5674 to 0x007F5706): from neutral, a yaw target turns the yaw alone, a pitch target the pitch alone.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_a_short_step_turns_toward_the_target() {
        let cfg = config_of(10.0, 10.0);
        let mut c = Controller::new(cfg, Some(6.0));
        c.update(0.1, turn_of((30f32.to_radians(), 0.0)));
        let (yaw, pitch) = c.angles();
        assert!(
            (yaw.to_degrees() - 1.0).abs() < 0.01 && pitch.abs() < 1e-4,
            "{yaw} {pitch}"
        );
        // A second step goes on from where the first left it.
        c.update(0.1, turn_of((30f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&c) - 2.0).abs() < 0.01, "{}", yaw_degrees(&c));
        let mut c = Controller::new(cfg, Some(6.0));
        c.update(0.1, turn_of((0.0, 30f32.to_radians())));
        let (yaw, pitch) = c.angles();
        assert!(
            (pitch.to_degrees() - 1.0).abs() < 0.01 && yaw.abs() < 1e-4,
            "{yaw} {pitch}"
        );
    }

    /// PartLookAtController::Update 0x007F53E0: the yaw and the pitch are held to their ranges, the least first and then the
    /// most (0x007F5755 to 0x007F57EB), so a range upside down puts the part at its upper end, whatever the target.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_the_upper_end_wins_an_upside_down_range() {
        let mut inside = Controller::new(yaw_range_config(-20.0, 20.0), Some(6.0));
        inside.update(100.0, turn_of((10f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&inside) - 10.0).abs() < 1e-3);
        let mut past = Controller::new(yaw_range_config(-20.0, 20.0), Some(6.0));
        past.update(100.0, turn_of((60f32.to_radians(), 0.0)));
        assert!((yaw_degrees(&past) - 20.0).abs() < 1e-3, "{}", yaw_degrees(&past));
        let mut upside = Controller::new(yaw_range_config(30.0, -30.0), Some(6.0));
        upside.update(100.0, Quat::IDENTITY);
        assert!((yaw_degrees(&upside) + 30.0).abs() < 1e-3, "{}", yaw_degrees(&upside));
        // The pitch the same way: a range wholly above the level holds a level part at its least.
        let raised = PartConfig::from_row(RawRow {
            min_pitch: 5.0,
            max_pitch: 40.0,
            ..raw_row_of(10.0, 10.0)
        });
        let mut c = Controller::new(raised, Some(6.0));
        c.update(100.0, Quat::IDENTITY);
        let (yaw, pitch) = c.angles();
        assert!(
            (pitch.to_degrees() - 5.0).abs() < 1e-3 && yaw.abs() < 1e-5,
            "{yaw} {pitch}"
        );
    }

    /// PartLookAtController::Update 0x007F53E0: up is pitch / max_pitch above 0, down pitch / min_pitch at or below it, and the
    /// centre 1 less the one set (0x007F5841 to 0x007F5879).
    #[test]
    fn part_look_at_controller_update_0x007f53e0_the_weights_are_the_pitch_over_its_end() {
        let cfg = config_of(10.0, 10.0);
        let mut c = Controller::new(cfg, Some(6.0));
        c.update(100.0, turn_of((0.0, 30f32.to_radians())));
        let [centre, up, down] = c.pose().weights;
        let (_, pitch) = c.angles();
        assert!(
            (up - pitch / cfg.max_pitch).abs() < 1e-5 && (up - 1.0 / 3.0).abs() < 1e-3,
            "{up}"
        );
        assert_eq!((centre, down), (1.0 - up, 0.0));
        let mut c = Controller::new(cfg, Some(6.0));
        c.update(100.0, turn_of((0.0, -45f32.to_radians())));
        let [centre, up, down] = c.pose().weights;
        let (_, pitch) = c.angles();
        assert!(
            (down - pitch / cfg.min_pitch).abs() < 1e-5 && (down - 0.5).abs() < 1e-3,
            "{down}"
        );
        assert_eq!((centre, up), (1.0 - down, 0.0));
    }

    /// PartLookAtController::Update 0x007F53E0: the clips' time is NormalizedToClipTime (0x007F53C0) of the yaw's place in its
    /// range, (yaw - min) / (max - min) (0x007F587D to 0x007F5897): the middle of the range is the sweep's half, three quarters
    /// of the way up it three quarters of the sweep, the ends its start and its end.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_the_time_is_the_yaws_place_in_its_range() {
        let cfg = config_of(10.0, 10.0);
        let sweep = start_clips_sweep_length(cfg.rows[0], 6.0);
        let at = |yaw: f32| {
            let mut c = Controller::new(cfg, Some(6.0));
            c.update(100.0, turn_of((yaw.to_radians(), 0.0)));
            c.clip_time()
        };
        assert_eq!(at(0.0), normalized_to_clip_time(sweep, 0.5));
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        assert!(near(at(45.0), normalized_to_clip_time(sweep, 0.75)), "{}", at(45.0));
        assert!(near(at(-45.0), normalized_to_clip_time(sweep, 0.25)), "{}", at(-45.0));
        assert!(near(at(-90.0), FRAME_SECONDS), "{}", at(-90.0));
        assert!(near(at(90.0), normalized_to_clip_time(sweep, 1.0)), "{}", at(90.0));
    }

    /// PartLookAtController::Update 0x007F53E0: without the force, the pose is kept where the three weights and the time have
    /// each changed by less than the double 0.0001 at 0x00B10B98 (0x007F58B2 to 0x007F593C); one of them changing by that or
    /// more writes all four.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_the_pose_is_written_when_any_of_it_moved_by_the_threshold() {
        // The changes are compared with the double, which the float nearest it lies under.
        assert!(f64::from(0.0001_f32) < WRITE_THRESHOLD);
        let moved = |a: f32, b: f32| f64::from((a - b).abs()) >= WRITE_THRESHOLD;
        let mut c = Controller::new(config_of(10.0, 10.0), Some(6.0));
        let held = c.pose();
        assert_eq!(held.weights, [1.0, 0.0, 0.0]);
        // A thousandth of a degree each way: the time and the weights all move, by less than the threshold.
        c.update(100.0, turn_of((0.001f32.to_radians(), 0.001f32.to_radians())));
        assert_eq!(c.pose(), held);
        // A degree of yaw: the time moves 6 s / 180; the up weight, still under the threshold itself, is written with it.
        c.update(100.0, turn_of((1f32.to_radians(), 0.001f32.to_radians())));
        let written = c.pose();
        assert!(moved(written.time, held.time), "{written:?}");
        assert!(
            written.weights[1] > 0.0 && !moved(written.weights[1], held.weights[1]),
            "{written:?}"
        );
        assert_eq!(written.weights[0], 1.0 - written.weights[1]);
        // A weight alone: 5 degrees of pitch at the same yaw moves the up weight by 5 / 90.
        c.update(100.0, turn_of((1f32.to_radians(), 5f32.to_radians())));
        let pitched = c.pose();
        assert!(moved(pitched.weights[1], written.weights[1]), "{pitched:?}");
        assert!(!moved(pitched.time, written.time), "{pitched:?}");
    }

    /// PartLookAtController::Update 0x007F53E0: the force flag ([EBP+0x1C], 0x007F58A0), which StartClips passes as 1
    /// (0x007F5B75), writes the pose whatever the change: one held back by the threshold is written where the part stands.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_a_forced_update_writes_whatever_the_change() {
        let mut c = Controller::new(config_of(10.0, 10.0), Some(6.0));
        let held = c.pose();
        c.update(100.0, turn_of((0.001f32.to_radians(), 0.001f32.to_radians())));
        assert_eq!(c.pose(), held);
        c.start_clips();
        let forced = c.pose();
        assert!(forced.time > held.time && forced.weights[1] > 0.0, "{forced:?}");
        assert!(
            f64::from(forced.time - held.time) < WRITE_THRESHOLD && f64::from(forced.weights[1]) < WRITE_THRESHOLD,
            "{forced:?}"
        );
    }

    /// PartLookAtController::Update 0x007F53E0: the part's quaternion (+0x24) is stored on every update (0x007F5825 to
    /// 0x007F583B), before the write's test: the part moves though the pose is not written.
    #[test]
    fn part_look_at_controller_update_0x007f53e0_the_part_turns_though_the_pose_is_kept() {
        let mut c = Controller::new(config_of(10.0, 10.0), Some(6.0));
        let held = c.pose();
        c.update(100.0, turn_of((0.001f32.to_radians(), 0.001f32.to_radians())));
        assert_eq!(c.pose(), held);
        assert_ne!(c.current(), Quat::IDENTITY);
        let (yaw, pitch) = c.angles();
        assert!(
            (yaw.to_degrees() - 0.001).abs() < 1e-5 && (pitch.to_degrees() - 0.001).abs() < 1e-5,
            "{yaw} {pitch}"
        );
    }

    /// `CCCreature::OnAnimEventProjectileLoad` 0x006B6F60, 0x006B72DD: the look-at's +0x0B..+0x0D become 0, 0, 1 and +0x0E 1.
    #[test]
    fn on_anim_event_projectile_load_sets_the_loaded_look_at_parts() {
        let mut shots = crate::game::end_shared::LoadedShots::default();
        assert_eq!(shots.look_parts, [true, true, false]);
        shots.on_anim_event_projectile_load(1);
        assert_eq!(shots.look_parts, crate::game::end_shared::LOADED_LOOK_PARTS);
        assert!(shots.look_loaded);
    }

    /// LookAt::Enable 0x006CAB00: a look-at not in mode 1 goes to mode 1 (an Apply of dt 0 and the three turns forgotten); in mode 1 it
    /// does nothing. LookAt::ResetToNeutral 0x006CAB90 ends in Enable (0x006CABE5) for a look-at that was in mode 1, and in off otherwise.
    #[test]
    fn look_at_enable_0x006cab00_turns_a_look_at_on_and_reset_to_neutral_ends_in_it() {
        /// Fixture: clip seconds.
        const CLIP_SECONDS: f32 = 6.0;
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        let mut aim = Aim::default();
        aim.enable(&mut parts);
        assert_eq!(aim.mode, Mode::Automatic);
        aim.reset_to_neutral(&mut parts);
        assert_eq!(aim.mode, Mode::Automatic);
        assert_eq!(parts.head.angles(), (0.0, 0.0));
        let mut returning = Aim {
            mode: Mode::Returning,
            ..Aim::default()
        };
        returning.reset_to_neutral(&mut parts);
        assert_eq!(returning.mode, Mode::Off);
    }

    /// LookAt::ResetToNeutral 0x006CAB90: its Apply (0x006CABBB) does nothing in mode 0 (0x006CA990's first test), so a look-at that is off
    /// leaves the parts as they are and only forgets their turns; from any other mode the Apply snaps them to neutral.
    #[test]
    fn reset_to_neutral_0x006cab90_snaps_the_parts_only_when_the_look_at_was_on() {
        let turned = Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 0.0, 0.0);
        let turn = |mode| {
            let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
            parts.apply(turned, LONG_FRAME);
            let held = parts.head.angles();
            assert_ne!(held, (0.0, 0.0), "the head has turned");
            let mut aim = Aim { mode, ..Aim::default() };
            aim.reset_to_neutral(&mut parts);
            (held, parts.head.angles())
        };
        let (held, after) = turn(Mode::Off);
        assert_eq!(after, held, "mode 0: Apply returns at once");
        let (_, after) = turn(Mode::Returning);
        assert_eq!(after, (0.0, 0.0), "any other mode: snapped to neutral");
    }

    /// Parts with all three clips, all three switched on, turned mid-way toward a big turn (a short frame: every part still turning).
    fn turning_parts() -> Parts {
        let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
        parts.switches.primary = [true; 3];
        parts.apply(Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 20.0, 0.0), SHORT_FRAME);
        parts
    }

    /// LookAt::ResetToNeutral 0x006CAB90: an automatic or returning look-at goes to mode 2 with the aim dirty (0x006CAB9E, 0x006CABA8),
    /// and its one Apply (0x006CABBB) of [`RESET_TO_NEUTRAL_DT`] snaps all three parts to neutral.
    #[test]
    fn reset_to_neutral_0x006cab90_snaps_every_part_of_an_on_look_at() {
        for mode in [Mode::Automatic, Mode::Returning] {
            let mut parts = Parts::new(PartConfig::shipped(), [Some(CLIP_SECONDS); 3]);
            parts.switches.primary = [true; 3];
            parts.apply(Quat::from_yaw_pitch_roll(BIG_TURN_DEGREES, 20.0, 0.0), LONG_FRAME);
            for c in [parts.eyes, parts.head, parts.body] {
                assert_ne!(c.angles(), (0.0, 0.0), "turned before, from {mode:?}");
            }
            let mut aim = Aim { mode, ..Aim::default() };
            aim.reset_to_neutral(&mut parts);
            for c in [parts.eyes, parts.head, parts.body] {
                assert_eq!(c.angles(), (0.0, 0.0), "from {mode:?}");
            }
        }
    }

    /// LookAt::ResetToNeutral 0x006CAB90: an off look-at is not applied (Apply's mode-0 exit, 0x006CA996): every part stays where it
    /// was and the look-at stays off.
    #[test]
    fn reset_to_neutral_0x006cab90_leaves_an_off_look_ats_parts_and_mode() {
        let mut parts = turning_parts();
        let before = [parts.eyes.current(), parts.head.current(), parts.body.current()];
        let mut aim = Aim::default();
        aim.reset_to_neutral(&mut parts);
        assert_eq!(
            [parts.eyes.current(), parts.head.current(), parts.body.current()],
            before
        );
        assert_eq!(aim.mode, Mode::Off);
    }

    /// LookAt::ResetToNeutral 0x006CAB90: a returning look-at ends off (0x006CABCC); only mode 1 passes `CMP EDI, 1` (0x006CABC6) to
    /// Enable.
    #[test]
    fn reset_to_neutral_0x006cab90_ends_a_returning_look_at_off() {
        let mut parts = turning_parts();
        let mut aim = Aim {
            mode: Mode::Returning,
            ..Aim::default()
        };
        aim.reset_to_neutral(&mut parts);
        assert_eq!(aim.mode, Mode::Off);
    }

    /// LookAt::ResetToNeutral 0x006CAB90: an automatic look-at ends automatic, through the tail jump to Enable (0x006CABE5) on the mode 0
    /// just written: one Apply of the automatic aim with a dt of 0, the turns forgotten again.
    #[test]
    fn reset_to_neutral_0x006cab90_enables_an_automatic_look_at_again() {
        let mut parts = turning_parts();
        let mut expected = parts;
        expected.apply(Quat::IDENTITY, RESET_TO_NEUTRAL_DT);
        expected.forget_turns();
        expected.apply(Quat::IDENTITY, 0.0);
        expected.forget_turns();
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.reset_to_neutral(&mut parts);
        assert_eq!(aim.mode, Mode::Automatic);
        assert_eq!(parts, expected);
    }

    /// LookAt::ResetToNeutral 0x006CAB90: the three turn timers (+0x24, +0x68, +0xAC) are -1.0 after it in every mode (0x006CABC9 to
    /// 0x006CABDA), an off look-at's too, though nothing was applied.
    #[test]
    fn reset_to_neutral_0x006cab90_forgets_the_turns_in_every_mode() {
        let parts = turning_parts();
        let mut unforgotten = parts;
        let mut expected = parts;
        expected.forget_turns();
        assert_ne!(unforgotten, expected, "the parts are mid-turn");
        let mut off = parts;
        Aim::default().reset_to_neutral(&mut off);
        assert_eq!(off, expected, "off");
        unforgotten.apply(Quat::IDENTITY, RESET_TO_NEUTRAL_DT);
        let mut expected = unforgotten;
        expected.forget_turns();
        let mut returning = parts;
        Aim {
            mode: Mode::Returning,
            ..Aim::default()
        }
        .reset_to_neutral(&mut returning);
        assert_eq!(returning, expected, "returning");
    }

    /// LookAt::ResetToNeutral 0x006CAB90 then Enable 0x006CAB00: Enable's Apply has a dt of 0 (0x006CAB24), so the parts the reset
    /// left at neutral stay there even where the automatic aim is a turned neutral offset (`SetNeutralOffset` 0x006C9FE0).
    #[test]
    fn reset_to_neutral_0x006cab90_leaves_the_parts_at_neutral_through_enable() {
        let mut parts = turning_parts();
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_neutral_offset(30.0, 10.0);
        aim.reset_to_neutral(&mut parts);
        assert_eq!(aim.mode, Mode::Automatic);
        for c in [parts.eyes, parts.head, parts.body] {
            assert_eq!(c.angles(), (0.0, 0.0));
        }
    }

    /// GameModeExplore::UpdateCursorShape 0x0070F600, the hover countdown (0x0070FE4F to 0x0070FE9E): the frame the countdown reaches 0
    /// does not give the look; the next does, once.
    #[test]
    fn update_cursor_shape_0x0070f600_gives_the_look_the_frame_after_the_countdown_reaches_zero() {
        use crate::animation::look_at::{CursorHover, Slot2};
        use crate::random::Randoms;
        /// Fixture: hovered.
        const HOVERED: u32 = 7;
        /// Fixture: first frame.
        const FIRST_FRAME: f32 = 0.016;
        /// Fixture: frame.
        const FRAME: f32 = 0.1;
        /// Fixture: most frames.
        const MOST_FRAMES: i32 = 100;
        let globals = Globals::shipped();
        let mut rng = Randoms::default();
        let mut hover = CursorHover::default();
        assert_eq!(
            hover.update(FIRST_FRAME, Some((HOVERED, false)), &globals, &mut rng),
            None
        );
        let mut frames = 0;
        let given = loop {
            frames += 1;
            let r = hover.update(FRAME, Some((HOVERED, false)), &globals, &mut rng);
            if r.is_some() || frames > MOST_FRAMES {
                break r;
            }
        };
        assert_eq!(given, Some(Slot2::Set(HOVERED)));
        // 250 to 499 ms at 100 ms a frame: three to five frames to 0, the look on the frame after.
        /// Fixture: the fewest frames the look can take (three to count down, one more to give it).
        const FEWEST_FRAMES: i32 = 4;
        /// Fixture: the most frames it can take (five to count down, one more).
        const MOST_FRAMES_TAKEN: i32 = 6;
        assert!((FEWEST_FRAMES..=MOST_FRAMES_TAKEN).contains(&frames), "{frames}");
    }
}
