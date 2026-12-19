use crate::math::angle::degrees_to_radians;
use crate::math::{Quat, Vec3};
use crate::tables::look_at;
use crate::world::game::Data;

/// The controllers' order in the look-at (`LookAt::GetPartConfig` 0x007F6350: the settings row is the index).
/// `LookAt::Apply` (0x006CA990) runs them the other way round, the body first.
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

/// A part's settings as `LookAt::PartConfig::Load` (0x007F5C40) leaves them: every angle and speed in radians, the slow
/// and fast angles as the cosine of half of them (so they compare with a quaternion's dot), and the most it may turn in
/// yaw and in pitch held to the range its clips cover.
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
    /// `PartConfig::Load`'s arithmetic over a row's values: degrees to radians (the constant 0.017453279 at
    /// 0x00AF14C0); the slow and fast angles to cos(a / 2); then the most allowed is held to the least of itself (not
    /// under 0), the range's end and the range's start negated (0x007F5E43 to 0x007F5F9F), for yaw and for pitch.
    pub fn from_row(r: RawRow) -> Self {
        let rad = degrees_to_radians;
        // The degree multiply (0x007F5DED, the double at 0x00AF14C0) is stored as a float, the 0.5 multiply (the double
        // at 0x00AE70F8) is stored as a float again (0x007F5DFB), and only then is _CIcos (0x007F5E03) taken.
        let cos_half = |d: f32| f64::from(rad(d) * 0.5).cos() as f32;
        let (min_yaw, max_yaw, min_pitch, max_pitch) =
            (rad(r.min_yaw), rad(r.max_yaw), rad(r.min_pitch), rad(r.max_pitch));
        // The range's end is held to not under 0 again after the min with it (0x007F5E92 to 0x007F5E99), before the min
        // with the range's start negated.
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

    /// Part of `LookAt::EnsureConfigsLoaded`: `EnsureConfigsLoaded` (0x007F62F0) reading a part's row of table 229 (the
    /// IDs 0, 1 and 2 are the eyes, head and body, the `Controller` column naming them); none where the install has no
    /// such row.
    pub fn load_part_config(data: &dyn Data, which: Which) -> Option<Self> {
        let row = which as i32;
        Some(Self::from_row(RawRow {
            rows: [
                look_at::look_center_animation(data, row)?,
                look_at::lookup_animation(data, row)?,
                look_at::look_down_animation(data, row)?,
            ],
            min_yaw: look_at::min_animation_yaw(data, row)?,
            max_yaw: look_at::max_animation_yaw(data, row)?,
            min_pitch: look_at::min_animation_pitch(data, row)?,
            max_pitch: look_at::max_animation_pitch(data, row)?,
            min_speed: look_at::min_speed(data, row)?,
            max_speed: look_at::max_speed(data, row)?,
            slow_angle: look_at::slow_angle(data, row)?,
            fast_angle: look_at::fast_angle(data, row)?,
            max_allowed_yaw: look_at::max_allowed_yaw(data, row)?,
            max_allowed_pitch: look_at::max_allowed_pitch(data, row)?,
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

/// What was last written to a part's clips (`SetWeight` 0xA5C840 and `SetTime` 0xA5C980, ctrl +0x30 to +0x3C): the
/// weights of the centre, up and down clips, and the time all three are set to, in seconds. It moves only when the
/// controller writes (see [`Controller::update`]), so it can trail the part's own turn by less than
/// [`WRITE_THRESHOLD`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub weights: [f32; 3],
    pub time: f32,
}

/// The least a weight or the time must have moved from what was written for the clips to be written again (the double
/// at 0x00B10B98, tested at 0x007F58D8, 0x007F58FA, 0x007F591C and 0x007F593C). Each change is stored as a float and
/// compared with the double as it is, so a change of the float nearest 0.0001, just under it, is still too small.
pub const WRITE_THRESHOLD: f32 = 0.0001_f32.next_up();

/// The step above which a part snaps to its target (the qword at 0x00AFFE90, compared at 0x007F5637):
/// 0x3FF921FB60000000, the float pi/2 widened (1.5707963705062866), not the double pi/2, so a step of exactly the float
/// pi/2 still turns.
pub const SNAP_STEP: f32 = std::f32::consts::FRAC_PI_2;

/// One animation frame in seconds (`g_secondsPerAnimationFrame`): the clips' first frame is a placeholder, so a sweep's
/// time runs from here to the clip's end (`NormalizedToClipTime`, 0x007F53C0).
pub const FRAME_SECONDS: f32 = 1.0 / 30.0;

/// `PartLookAtController::NormalizedToClipTime` (0x007F53C0): the clips' time for `u`, the sweep's place from 0 at the
/// least yaw to 1 at the most: the sweep's length (`sweep_length`, the controller's +0x20, the clips' length less the
/// placeholder frame) times `u`, plus one frame (the double at 0x00B231B8, [`FRAME_SECONDS`] widened). The product
/// and the sum (`FMUL`, `FADD` at 0x007F53C3, 0x007F53C7) are each a float's though kept in the FPU's register: the
/// game thread's x87 rounds to 24 bits (device flags 0x00865610, see [`crate::ai::ai_slice::ms_of`]).
pub fn normalized_to_clip_time(sweep_length: f32, u: f32) -> f32 {
    sweep_length * u + FRAME_SECONDS
}

/// The sweep's length `PartLookAtController::StartClips` (0x007F5A20) stores (+0x20) for a part whose centre clip, the
/// row `center_row`, lasts `center_seconds`. It is the centre clip's length in whole milliseconds
/// (`AnimBase::GetNodeLengthById` 0x00A5F7A0 at 0x007F5AC8, [`crate::animation::get_node_length_by_id`]), in seconds
/// (the double 0.001 at 0x00AE7118, [`crate::ai::ai_slice::SECONDS_PER_MS`]), less the placeholder frame (the double at
/// 0x00B231B8, [`FRAME_SECONDS`] widened), each step a float's by the game thread's 24-bit x87 (0x007F5AD7 to
/// 0x007F5AEE; device flags 0x00865610, see [`crate::ai::ai_slice::ms_of`]). The
/// length is asked only of a clip the creature has (the JZ at 0x007F5AB9), so it is the clip's own seconds in whole
/// milliseconds by either of `GetNodeLengthById`'s ways (`AnimClip::GetLengthMs` 0x00A38ED0, or `GetNodeLengthByName`
/// 0x00A5EE50's truncation at 0x00A5EEA6).
pub fn start_clips_sweep_length(center_row: i32, center_seconds: f32) -> f32 {
    let ms = crate::animation::get_node_length_by_id(center_row, Some(center_seconds), true);
    crate::ai::ai_slice::secs_of_ms(ms as f32) - FRAME_SECONDS
}

/// One part's controller: the exe's `PartLookAtController` (0x44 bytes; `Update` 0x007F53E0). It holds where the part
/// is turned to (a quaternion from the creature's facing), the speed it turns at (-1 for none begun), and the settings'
/// speeds times the look-at's multiplier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Controller {
    pub config: PartConfig,
    /// The quaternion the part is at (+0x24 of the look-at's struct, +0x20 of the controller's).
    pub(super) current: Quat,
    /// +0x10: the speed it turns at, only rising while a turn lasts.
    pub(super) speed: f32,
    /// +8 and +0xC: the settings' speeds times the multiplier (`SetTurnSpeedMultiplier` 0x006C9F10).
    pub(super) min_speed: f32,
    pub(super) max_speed: f32,
    /// +0x20 where +0x1C (the creature has the part's centre clip, `HasAnimationById` 0x00A5D920) is set: the centre
    /// clip's length in seconds less the placeholder frame ([`start_clips_sweep_length`]). A part without clips stays
    /// at the identity.
    pub(super) sweep_length: Option<f32>,
    /// What the clips were last given (+0x30 to +0x3C, all 0 as the constructor leaves them).
    pub(super) written: Pose,
}

impl Controller {
    /// `PartLookAtController`'s constructor (0x007F5BC0: the settings' speeds, the turn speed -1, the identity
    /// quaternion, nothing written) and, where it has an owner, `StartClips` (0x007F5A20): `clip_length`, the centre
    /// clip's length in seconds, is `Some` where the creature has the part's centre clip (`HasAnimationById` of the
    /// centre row alone, 0x007F5A9C), the sweep then [`start_clips_sweep_length`], and one update with the identity and
    /// the write forced puts the clips at the centre (the playing itself is the host's, from [`Self::pose`]).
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

    /// The part's blend timer back to -1.0 (+0x24, +0x68, +0xAC of the look-at: `Enable` 0x006CAB00, `ResetToNeutral`
    /// 0x006CAB90).
    pub fn forget_turn(&mut self) {
        self.speed = -1.0;
    }

    /// Part of `PartLookAtController::StartClips` (0x007F5A20): refreshes whether the part has a centre clip
    /// (`HasAnimationById` 0x007F5A9C) and its sweep length (`GetNodeLengthById` 0x007F5AC8), then forces a write at
    /// the current rotation if the clip is present.
    pub fn start_clips_with_length(&mut self, clip_length: Option<f32>) {
        self.sweep_length = clip_length.map(|l| start_clips_sweep_length(self.config.rows[0], l));
        self.start_clips();
    }

    /// `PartLookAtController::StartClips` (0x007F5A20) on a controller that has run: where the part has its centre clip
    /// (`HasAnimationById` of the centre row, the byte at +0x1C) the clips are begun again and one update with a dt of
    /// 0, the part's own quaternion (+0x24 to +0x30, 0x007F5B72) and the write forced (`PUSH 1` at 0x007F5B75, the last
    /// argument of the `Update` call) puts them at where the part is. A part without clips does nothing (the JZ at
    /// 0x007F5AB9).
    ///
    /// The exe asks `HasAnimationById` (0x007F5A9C) and the centre clip's length (0x007F5AC8) anew on each call, so a
    /// tree `CCCreature::ApplyAnimationTree` (0x006B5B30) has just added can give a part its clips or another length.
    /// That asking is [`Self::start_clips_with_length`]'s: the host resolves the part's clips again from the creature's
    /// trees as they stand once they have changed and hands the centre clip's length in, and this runs on the answer
    /// last stored, there or at [`Self::new`]. The stops and plays of the three clip nodes (slot +0x60 at 0x007F5A54
    /// to 0x007F5A76, slot +0x58 at 0x007F5B12 to 0x007F5B70: the centre at weight 1, up and down at 0) are the host's
    /// too, which plays the clips from [`Self::pose`] as the forced update leaves it.
    pub fn start_clips(&mut self) {
        if self.sweep_length.is_some() {
            self.step(0.0, self.current, true);
        }
    }

    /// Part of `SetTurnSpeedMultiplier` (0x006C9F10): one part's share, the settings' speeds times `k`, the turn in
    /// hand forgotten.
    pub fn set_turn_speed_multiplier(&mut self, k: f32) {
        self.min_speed = self.config.min_speed * k;
        self.max_speed = self.config.max_speed * k;
        self.speed = -1.0;
    }

    /// `PartLookAtController::Update` (0x007F53E0), given the quaternion the part is to look along (from the creature's
    /// facing): the target limited as the settings allow, the part turned toward it at a speed from the angle left to
    /// turn (a snap where the step passes a right angle or reaches it), its yaw and pitch held to the range the clips
    /// cover. The clips are written only when a weight or the time has moved by [`WRITE_THRESHOLD`] from what they were
    /// given, or when the write is forced (the fifth argument, which every caller of `LookAt::Apply`, 0x006CAB24,
    /// 0x006CAB69, 0x006CABBB, 0x006CB30A and 0x007D0E9A, passes as 0, and `StartClips` as 1). The write itself
    /// (`SetWeightById` 0x00A5C840 and `SetAnimationTimeById` 0x00A5C980 on the creature's animation, 0x007F597C to
    /// 0x007F5A0A) is left to the host, which plays [`Self::pose`].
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
        let t = 1.0 - (dot - cfg.cos_fast) / (cfg.cos_slow - cfg.cos_fast);
        // Held to 0..1 by two compares (0x007F55D7, 0x007F55E4): not above 0, a NaN with it, is 0; then not below 1
        // is 1.
        let t = if t > 0.0 { t.min(1.0) } else { 0.0 };
        let candidate = (self.max_speed - self.min_speed) * t + self.min_speed;
        // The speed only rises while a turn lasts: the one held is kept only where the candidate is below it
        // (0x007F5611, the `jp` after `test ah, 5`), so a NaN candidate replaces it.
        if candidate.partial_cmp(&self.speed) != Some(std::cmp::Ordering::Less) {
            self.speed = candidate;
        }
        let step = self.speed * dt;
        // The step is a float (stored at 0x007F562F), so its half (0x007F5648, stored as a float at 0x007F564E) is
        // exact.
        if step > SNAP_STEP || f64::from(step * 0.5).cos() as f32 <= dot {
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
        // The pitch over the end of the range on its side (0x007F584B to 0x007F586A), the centre 1 less that
        // (0x007F5872). The divisions here and the sweep's are the exe's, unguarded: the shipped table's ranges are all
        // -45..45.
        let (up, down) = if pitch > 0.0 {
            (pitch / cfg.max_pitch, 0.0)
        } else {
            (0.0, pitch / cfg.min_pitch)
        };
        // The yaw's place in its range (0x007F587D to 0x007F588C).
        let sweep = (yaw - cfg.min_yaw) / (cfg.max_yaw - cfg.min_yaw);
        let now = Pose {
            weights: [1.0 - (up + down), up, down],
            time: normalized_to_clip_time(sweep_length, sweep),
        };
        // Kept only where every change is below the threshold (0x007F58D5 to 0x007F593C): a NaN change writes.
        let moved = |a: f32, b: f32| (a - b).abs().partial_cmp(&WRITE_THRESHOLD) != Some(std::cmp::Ordering::Less);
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
pub(super) fn yaw_pitch(q: Quat) -> (f32, f32) {
    (degrees_to_radians(q.yaw()), degrees_to_radians(q.pitch()))
}

/// The target limited as the controller limits it (`PartLookAtController::Update` 0x007F53E0, 0x007F5456 to
/// 0x007F5599): one limit on the whole rotation's angle, `a * MaxAllowedYaw + (1 - a) * MaxAllowedPitch`, where `a` is
/// |z| of the normalised cross product of the neutral forward and the target's (the constant at 0x00C11C80 is (0, 0,
/// 1): read in the data), so a turn about the vertical takes the yaw limit and one about a horizontal axis the pitch
/// limit. A target whose |w| is under cos(limit / 2) is rebuilt as that angle about the same axis (`FromAxisAngle`
/// 0x004CBC40), taken to its yaw and pitch and put together again with no roll.
pub fn limit_target(target: Quat, cfg: &PartConfig) -> Quat {
    // `GetYAxis` of the target and `Vector3::Normalized` (0x00451A30) of it and of the cross: a target looking straight
    // ahead or straight back has no cross, and its axis is (1, 0, 0).
    let ahead = target.y_axis().normalized();
    let axis = Vec3::Y.cross(ahead).normalized();
    let a = axis.z.abs();
    let limit = (1.0 - a) * cfg.allowed_pitch + cfg.allowed_yaw * a;
    // Kept unless |w| is below the cosine (0x007F5528: `jp` after `test ah, 5`, so a NaN keeps it too).
    let cos = f64::from(limit * 0.5).cos() as f32;
    if target.w.abs().partial_cmp(&cos) != Some(std::cmp::Ordering::Less) {
        return target;
    }
    // `Quaternion::Pitch` and `Yaw` of the rebuilt turn, in degrees as `FromYawPitchRoll` takes them.
    let limited = Quat::from_axis_angle(axis, limit);
    Quat::from_yaw_pitch_roll(limited.yaw(), limited.pitch(), 0.0)
}

/// Which parts are on: the three bytes at +8 (eyes, head, body) and the alternate three at +0xB that the look-at uses
/// while a shot is loaded (+0xE; `LookAt::Apply` 0x006CA990). Made (`InitState` 0x006C9F80) with the eyes and head on
/// and the body off in both; the stance switch (`CCCreature::SetCombatTrees` 0x006A7F30) puts the eyes and head off in
/// the first set for combat and on out of it; the loaded shot's set has the body on and the eyes and head off
/// (`end_shared.rs`: the projectile load sets it).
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

    /// Part of `CCCreature::SetCombatTrees`: `CCCreature::SetCombatTrees` (0x006A7F30): byte +0xA (body) is stored 0
    /// (0x006A7FC7), bytes 8 and 9 are 1 out of combat and 0 in it (0x006A7FCA).
    pub fn set_parts_for_combat(&mut self, combat: bool) {
        // 0x006A7FC7: the body byte (+0xA) is stored 0, the eyes and head after it (0x006A7FCA).
        let [eyes, head, body] = &mut self.primary;
        *body = false;
        *eyes = !combat;
        *head = !combat;
    }
}

/// The |w| from which a part that is off counts as at neutral and is left as it is (`ApplyPart` 0x006CA150: the double
/// at 0x00AFF3D0, 0.9999, compared at 0x006CA1C3). This is the first float at or above that bound.
pub(super) const AT_NEUTRAL_W: f32 = 0.9999_f32.next_up();

/// The body, the head and the eyes of a creature: the three controllers `LookAt::Apply` (0x006CA990) runs in turn, each
/// handed what the one before left: the target times the conjugate of where that part now is (`ApplyPart` 0x006CA150).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parts {
    pub eyes: Controller,
    pub head: Controller,
    pub body: Controller,
    pub switches: Switches,
}

impl Parts {
    /// The three controllers for these settings (eyes, head, body) and the length in seconds of the centre clip of
    /// those that have one (`StartClips` 0x007F5A20).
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

    /// Part of `LookAt::StartPartClips` (0x006C9EF0) (`crate::animation::looking::LookAt::start_part_clips`):
    /// refreshes each part's centre-clip length from the live animation trees and restarts its clips.
    pub fn start_clips_with_lengths(&mut self, clip_lengths: [Option<f32>; 3]) {
        self.eyes.start_clips_with_length(clip_lengths[0]);
        self.head.start_clips_with_length(clip_lengths[1]);
        self.body.start_clips_with_length(clip_lengths[2]);
    }

    /// Part of `LookAt::StartPartClips` (0x006C9EF0) (`crate::animation::looking::LookAt::start_part_clips`):
    /// `StartClips` of the three controllers (at +0x10, +0x54 and +0x98), the eyes', head's and body's, in the order
    /// the struct holds them.
    pub fn start_clips(&mut self) {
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

    /// Part of `LookAt::Apply` (0x006CA990) ([`super::Aim::apply_steps`]): the three `ApplyPart` calls with the target
    /// rotation, the body, the head and the eyes in turn. A part that is
    /// on is updated to the target it is handed; one that is off is sent to neutral (updated to the identity, unless it
    /// is there already, 0x006CA1AA, when it hands nothing on); either way the next part's target is this one's times
    /// the conjugate of where this one is. Answers what is left of the target after the three (the exe's local
    /// quaternion that `ApplyPart` updates in place, 0x006CAA41 `LEA EAX, [ESP + 0x10]`), which `Aim::finish_apply`
    /// tests. Not ported: `ApplyDegreeTuning` (0x007F5FB0, the call at 0x006CA9C0) rebuilds the parts' settings from
    /// their copies in degrees only with the byte 0x00C39099 set, which nothing in the game sets; the global enable
    /// byte 0x00C03944 (0x006CA9A3) is 1 in the data and written by nothing. The mode 0 exit (0x006CA996) is the
    /// callers', who hold the mode.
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
            } else if c.current.w.abs() < AT_NEUTRAL_W {
                c.update(dt, Quat::IDENTITY);
            } else {
                continue;
            }
            rest = rest * c.current.conjugate();
        }
        rest
    }
}
