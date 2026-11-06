//! The look-at's rules (issue #392; creature/lookat.rs is the Bevy side): where a creature's head and eyes turn, how far and how
//! fast, who it glances at and the weights of the clips that show it. Lib-agent-2's reading of the engine (DAOLib
//! dev/ANIMATION.md "Clamp"): `PartLookAtController::Update` 0x007F53E0, `LookAt::Apply` 0x006CA990, the glance decision
//! (globals rows 3 to 6).
//!
//! Angles are radians from the creature's facing: the yaw toward +x negative as the game measures it (0 straight ahead), the
//! pitch up positive.

use super::quat::{Quat, Vec3, normalize_or_zero};
use std::f32::consts::{FRAC_PI_2, PI, TAU};

/// What a part turned (head or eyes) is doing: where it looks now (yaw and pitch from the creature's facing, radians) and the
/// speed it turns at, -1 for none begun.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Part {
    pub yaw: f32,
    pub pitch: f32,
    pub speed: f32,
}

impl Part {
    /// Looking straight ahead and none turning.
    pub const NEUTRAL: Self = Self {
        yaw: 0.0,
        pitch: 0.0,
        speed: -1.0,
    };
}

/// The limits and speeds of a part: `look_at` table 229's rows (Eyes, Head), in degrees and degrees a second: the most it may
/// turn in yaw and pitch, and its speed from the angle left to turn.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub yaw: f32,
    pub pitch: f32,
    pub slow: (f32, f32),
    pub fast: (f32, f32),
}

pub const EYES: Limits = Limits {
    yaw: 20.0,
    pitch: 10.0,
    slow: (10.0, 360.0),
    fast: (25.0, 360.0),
};
pub const HEAD: Limits = Limits {
    yaw: 45.0,
    pitch: 10.0,
    slow: (20.0, 20.0),
    fast: (55.0, 200.0),
};
/// The clips' sweep and the pitch that gives a clip full weight (table 229's animation range), degrees.
pub const ANIMATION_RANGE: f32 = 45.0;
/// The height of a creature's eyes over its feet, where the engine takes the midpoint of its eye bones (0x006A1BF0).
pub const EYE_HEIGHT: f32 = 1.6;

/// A yaw and a pitch as one turn, yaw about z then pitch about x (0x004EE200).
pub fn turn_of((yaw, pitch): (f32, f32)) -> Quat {
    Quat::from_yaw_pitch(yaw, pitch)
}

/// The target (yaw, pitch) limited as the controller limits its target quaternion (`PartLookAtController::Update` 0x007F53E0,
/// 0x007F5456 to 0x007F54E9; lib-agent-2, DAOLib dev/ANIMATION.md "Clamp"): one limit on the whole rotation's angle,
/// `a * MaxAllowedYaw + (1 - a) * MaxAllowedPitch`, where `a` is |z| of the normalised cross product of the neutral and the
/// target direction (the constant at 0x00C11C80 is (0, 0, 1)), so a turn about the vertical takes the yaw limit, one about a
/// horizontal axis the pitch limit and a slanted one the blend. A rotation whose |w| is under cos(limit / 2) is rebuilt about
/// its own axis at the limit (0x004CBC40); there are no separate yaw and pitch clamps. INFERRED (#169): that the direction
/// crossed with the target's is the neutral forward (+y), the quaternion being relative to the creature's facing.
pub fn limited(target: (f32, f32), limits: &Limits) -> (f32, f32) {
    let q = turn_of(target);
    let ahead = q.rotate([0.0, 1.0, 0.0]);
    // Y x v.
    let axis = normalize_or_zero([ahead[2], 0.0, -ahead[0]]);
    let a = axis[2].abs();
    let limit = (a * limits.yaw.to_radians() + (1.0 - a) * limits.pitch.to_radians()).min(PI);
    if q.w.abs() >= (limit / 2.0).cos() {
        return target;
    }
    let about = normalize_or_zero([q.x, q.y, q.z]);
    let sign = if q.w.is_sign_negative() { -1.0 } else { 1.0 };
    let about = [about[0] * sign, about[1] * sign, about[2] * sign];
    let (yaw, pitch, _) = Quat::from_axis_angle(about, limit).to_euler_zxy();
    (yaw, pitch)
}

/// A part turned toward a target (yaw, pitch) as `PartLookAtController::Update` does (with the controllers' turn-speed
/// multiplier, `LookAt::SetTurnSpeedMultiplier` 0x006C9F10: their speeds times k): the target limited to what the part may
/// turn, the speed from the angle left (rising only while the turn lasts), a step that reaches the target snapping to it.
pub fn turn(part: &mut Part, target: (f32, f32), limits: &Limits, multiplier: f32, dt: f32) {
    let (yaw, pitch) = limited(target, limits);
    let (dy, dp) = (yaw - part.yaw, pitch - part.pitch);
    let left = (dy * dy + dp * dp).sqrt();
    if left < 1e-4 {
        part.yaw = yaw;
        part.pitch = pitch;
        part.speed = -1.0;
        return;
    }
    let degrees = left.to_degrees();
    let t = ((degrees - limits.slow.0) / (limits.fast.0 - limits.slow.0).max(1e-3)).clamp(0.0, 1.0);
    let candidate = (limits.slow.1 + (limits.fast.1 - limits.slow.1) * t).to_radians() * multiplier;
    part.speed = part.speed.max(candidate);
    let step = part.speed * dt;
    if step >= left {
        part.yaw = yaw;
        part.pitch = pitch;
        part.speed = -1.0;
    } else {
        part.yaw += dy * step / left;
        part.pitch += dp * step / left;
    }
}

/// The head and the eyes of a creature.
#[derive(Clone, Copy, Debug)]
pub struct Parts {
    pub head: Part,
    pub eyes: Part,
}

impl Default for Parts {
    fn default() -> Self {
        Self::neutral()
    }
}

impl Parts {
    /// Both looking straight ahead and none turning (`ResetToNeutral`).
    pub const fn neutral() -> Self {
        Self {
            head: Part::NEUTRAL,
            eyes: Part::NEUTRAL,
        }
    }

    /// The parts in the engine's order, the head before the eyes (0x006CA990), each handed what the one before left: the
    /// target times the conjugate of where that part now is (0x006CA150), so the eyes turn only by what the head does not.
    pub fn turn(&mut self, target: (f32, f32), multiplier: f32, dt: f32) {
        turn(&mut self.head, target, &HEAD, multiplier, dt);
        let rest = turn_of(target) * turn_of((self.head.yaw, self.head.pitch)).conjugate();
        let (yaw, pitch, _) = rest.to_euler_zxy();
        turn(&mut self.eyes, (yaw, pitch), &EYES, multiplier, dt);
    }
}

/// The yaw from the creature's `facing` (radians about z) and the pitch to the point `p` seen from `eye`.
pub fn angles(eye: [f32; 3], facing: f32, p: [f32; 3]) -> (f32, f32) {
    let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
    let yaw = (f32::atan2(-d[0], d[1]) - facing + PI).rem_euclid(TAU) - PI;
    (yaw, f32::atan2(d[2], d[0].hypot(d[1])))
}

/// The target angles a look-at is given: both clamped to a quarter turn; none is neutral.
pub fn target_of(aim: Option<(f32, f32)>) -> (f32, f32) {
    aim.map_or((0.0, 0.0), |(yaw, pitch)| {
        (yaw.clamp(-FRAC_PI_2, FRAC_PI_2), pitch.clamp(-FRAC_PI_2, FRAC_PI_2))
    })
}

/// The slots in order, the first whose object is near enough (slot 1 with no limit, slot 3 within 5 m) and in front of the
/// creature (a positive dot with its forward axis, 0x008D8B60): each slot with its object's place (none for an empty slot or
/// the creature itself) and its range. The angles to it from `eye`, with the creature's `facing`.
pub fn aim(eye: [f32; 3], facing: f32, slots: [(Option<[f32; 3]>, f32); 2]) -> Option<(f32, f32)> {
    slots
        .into_iter()
        .filter_map(|(place, limit)| {
            let t = place?;
            let p = [t[0], t[1], t[2] + EYE_HEIGHT];
            let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
            ((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() <= limit).then(|| angles(eye, facing, p))
        })
        .find(|(yaw, _)| yaw.abs() < FRAC_PI_2)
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

/// The look-at's aim: the quaternion its three controllers are given (`LookAt` +0x15C), and what it is rebuilt from.
/// `LookAt::InitState` (0x006C9F80): mode off, no target, the neutral the identity (the constructors, 0x006CA690 and 0x006CA800),
/// the aim dirty and the look-at enabled.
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
        }
    }
}

impl Aim {
    /// `SetNeutralOffset` (0x006C9FE0): the neutral as a yaw and a pitch (roll 0), the aim to be rebuilt.
    pub fn set_neutral_offset(&mut self, yaw: f32, pitch: f32) {
        self.neutral = Quat::from_yaw_pitch(yaw, pitch);
        self.dirty = true;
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

    /// `RecomputeTargetRotation` (0x006CA250), when the aim is dirty: in automatic mode with a target, the direction from `eye`
    /// to it as a yaw and a pitch, each clamped to a quarter turn either way (0x00B10B8C, 0x00B00618), as one quaternion times
    /// the inverse of the creature's `facing`; with no target the neutral; in any other mode the identity. Clears the dirty
    /// byte and returns the aim.
    pub fn recompute(&mut self, eye: Vec3, facing: Quat) -> Quat {
        if !self.dirty {
            return self.rotation;
        }
        self.rotation = match (self.mode, self.target) {
            (Mode::Automatic, Some(t)) => {
                let d = normalize_or_zero([t[0] - eye[0], t[1] - eye[1], t[2] - eye[2]]);
                let (yaw, pitch) = target_of(Some((f32::atan2(-d[0], d[1]), f32::atan2(d[2], d[0].hypot(d[1])))));
                turn_of((yaw, pitch)) * facing.inverse()
            }
            (Mode::Automatic, None) => self.neutral,
            _ => Quat::IDENTITY,
        };
        self.dirty = false;
        self.rotation
    }
}

/// A creature's glances: who it looks at, when it next decides, the multiplier on its turn speeds and its own random numbers.
#[derive(Clone, Debug)]
pub struct Glance {
    /// The object it glances at (slot 3 of the four candidate slots, `LookAt::SetTargetSlot` 0x006CA950).
    pub target: Option<u32>,
    /// The milliseconds to its next glance decision.
    pub next: f32,
    /// Whether it had a target last frame, for the multiplier drawn as one is acquired or lost.
    pub had: bool,
    /// The multiplier on its turn speeds (0.75 to 1 on acquiring a target, 0.4 to 0.6 on losing one).
    pub multiplier: f32,
    pub rng: u32,
}

impl Glance {
    pub fn new(rng: u32, next: f32) -> Self {
        Self {
            target: None,
            next,
            had: false,
            multiplier: 1.0,
            rng,
        }
    }

    /// The next of the creature's random numbers, 0 to 1.
    pub fn random(&mut self) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng % 10_000) as f32 / 10_000.0
    }

    /// The glance decision: every 1.5 to 4 s, 70 % to look at the player when not looking, and half to go on looking when
    /// looking; the controlled creature (`controlled`) has none.
    pub fn decide(&mut self, dt: f32, controlled: bool, player: u32) {
        self.next -= dt * 1000.0;
        if controlled {
            self.target = None;
        } else if self.next <= 0.0 {
            let roll = self.random() * 100.0;
            let looking = self.target == Some(player);
            let want = if looking { roll < 35.0 } else { roll < 70.0 };
            self.target = want.then_some(player);
            self.next = 1500.0 + self.random() * 2500.0;
        }
    }

    /// The multiplier on the turn speeds, drawn as a target is acquired (0.75 to 1) or lost (0.4 to 0.6, globals rows 3 to 6).
    pub fn acquire(&mut self, aimed: bool) {
        if aimed != self.had {
            let r = self.random();
            self.multiplier = if aimed { 0.75 + r * 0.25 } else { 0.4 + r * 0.2 };
        }
        self.had = aimed;
    }
}

/// How a part's clips are mixed at its yaw and pitch: the yaw the time in the clips (-45 degrees at their start to +45 at
/// their end, from 1/30 s) and the pitch the weights of the up or the down clip and the centre's the rest: the time and the
/// weights of the centre, up and down clips, for clips of `length` seconds.
pub fn clip_mix(part: &Part, length: f32) -> (f32, [f32; 3]) {
    let range = ANIMATION_RANGE.to_radians();
    let u = ((part.yaw / range + 1.0) / 2.0).clamp(0.0, 1.0);
    let time = u * (length - 1.0 / 30.0) + 1.0 / 30.0;
    let lean = (part.pitch / range).clamp(-1.0, 1.0);
    (time, [1.0 - lean.abs(), lean.max(0.0), (-lean).max(0.0)])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The aim is rebuilt only when asked for: a target set looks at it (yaw and pitch each held to a quarter turn), and
    /// losing it falls back to the neutral offset, never to the last target (`RecomputeTargetRotation` 0x006CA250).
    #[test]
    fn an_aim_follows_its_target_and_falls_back_to_the_neutral() {
        let mut aim = Aim {
            mode: Mode::Automatic,
            ..Aim::default()
        };
        aim.set_target_position(Some([0.0, 5.0, 0.0]));
        assert_eq!(aim.recompute([0.0; 3], Quat::IDENTITY), Quat::IDENTITY);
        // Behind the creature: the yaw is held at a quarter turn, not the half turn.
        aim.set_target_position(Some([0.0, -5.0, 0.0]));
        let q = aim.recompute([0.0; 3], Quat::IDENTITY);
        assert!(2.0 * q.w.abs().clamp(0.0, 1.0).acos() <= FRAC_PI_2 + 1e-3);
        aim.set_neutral_offset(0.3, 0.0);
        aim.set_target_position(None);
        assert_eq!(aim.recompute([0.0; 3], Quat::IDENTITY), Quat::from_yaw_pitch(0.3, 0.0));
        assert!(!aim.is_dirty());
        aim.mode = Mode::Off;
        aim.set_neutral_offset(0.0, 0.0);
        assert_eq!(aim.recompute([0.0; 3], Quat::IDENTITY), Quat::IDENTITY);
    }

    fn angle_of(t: (f32, f32)) -> f32 {
        2.0 * turn_of(t).w.abs().clamp(0.0, 1.0).acos()
    }

    /// A turn about the vertical takes the yaw limit, one about a horizontal axis the pitch limit, a slanted one the blend.
    #[test]
    fn the_limit_blends_by_the_axis() {
        let (yaw, pitch) = (HEAD.yaw.to_radians(), HEAD.pitch.to_radians());
        let vertical = limited((1.5, 0.0), &HEAD);
        assert!(
            (angle_of(vertical) - yaw).abs() < 1e-3,
            "vertical: {}",
            angle_of(vertical)
        );
        let horizontal = limited((0.0, 1.0), &HEAD);
        assert!(
            (angle_of(horizontal) - pitch).abs() < 1e-3,
            "horizontal: {}",
            angle_of(horizontal)
        );
        let slanted = limited((1.0, 1.0), &HEAD);
        let angle = angle_of(slanted);
        assert!(angle > pitch + 1e-3 && angle < yaw - 1e-3, "slanted: {angle}");
        // Inside the limit nothing changes.
        assert_eq!(limited((0.1, 0.05), &HEAD), (0.1, 0.05));
    }

    /// The head turns first and the eyes only by what it leaves: a target past the head's limit leaves the eyes the rest, and
    /// both end in the target's direction within their limits.
    #[test]
    fn the_eyes_turn_by_what_the_head_leaves() {
        let mut parts = Parts::neutral();
        let target = (60f32.to_radians(), 0.0);
        for _ in 0..600 {
            parts.turn(target, 1.0, 1.0 / 60.0);
        }
        assert!((parts.head.yaw - HEAD.yaw.to_radians()).abs() < 1e-3);
        assert!(
            (parts.eyes.yaw - 15f32.to_radians()).abs() < 2e-3,
            "{}",
            parts.eyes.yaw.to_degrees()
        );
        // No target: both come home.
        for _ in 0..600 {
            parts.turn((0.0, 0.0), 1.0, 1.0 / 60.0);
        }
        assert!(parts.head.yaw.abs() < 1e-3 && parts.eyes.yaw.abs() < 1e-3);
    }

    /// A point ahead is yaw 0, one to the creature's left (the game's +x negative: facing 0 is along +y) is positive about
    /// the exe's sign, and a point behind is not aimed at.
    #[test]
    fn the_aim_is_the_first_slot_in_front_and_in_range() {
        let eye = [0.0, 0.0, EYE_HEIGHT];
        let (yaw, pitch) = angles(eye, 0.0, [0.0, 3.0, EYE_HEIGHT]);
        assert!(yaw.abs() < 1e-6 && pitch.abs() < 1e-6);
        let (yaw, _) = angles(eye, 0.0, [-3.0, 0.0, EYE_HEIGHT]);
        assert!((yaw - FRAC_PI_2).abs() < 1e-5);
        // Slot 1 behind, slot 3 in front and near: slot 3.
        let found = aim(
            eye,
            0.0,
            [(Some([0.0, -2.0, 0.0]), f32::INFINITY), (Some([0.0, 3.0, 0.0]), 5.0)],
        );
        assert!(found.is_some_and(|(yaw, _)| yaw.abs() < 1e-5));
        // Slot 3 beyond 5 m: none.
        assert!(aim(eye, 0.0, [(None, f32::INFINITY), (Some([0.0, 6.0, 0.0]), 5.0)]).is_none());
        assert_eq!(target_of(None), (0.0, 0.0));
        assert_eq!(target_of(Some((3.0, -3.0))), (FRAC_PI_2, -FRAC_PI_2));
    }

    /// The glance decision runs every 1.5 to 4 s, the controlled creature never glances, and a target gained or lost draws its
    /// multiplier from the engine's ranges.
    #[test]
    fn a_glance_is_decided_every_few_seconds() {
        let mut g = Glance::new(2463534242, 100.0);
        g.decide(0.05, false, 7);
        assert!(g.target.is_none() && g.next == 50.0);
        let mut decided = 0;
        for _ in 0..2000 {
            let before = g.next;
            g.decide(0.01, false, 7);
            if g.next > before {
                decided += 1;
                assert!((1500.0..=4000.0).contains(&g.next));
            }
        }
        assert!(decided >= 4);
        g.decide(0.01, true, 7);
        assert!(g.target.is_none());
        g.acquire(true);
        assert!((0.75..=1.0).contains(&g.multiplier));
        g.acquire(false);
        assert!((0.4..=0.6).contains(&g.multiplier));
    }

    /// The clips' time follows the yaw from -45 to +45 degrees, the pitch gives the up or the down clip its weight and the
    /// centre the rest.
    #[test]
    fn the_clips_are_mixed_by_the_yaw_and_pitch() {
        let at = |yaw: f32, pitch: f32| clip_mix(&Part { yaw, pitch, speed: 0.0 }, 2.0);
        let (time, w) = at(-1.0, 0.0);
        assert!((time - 1.0 / 30.0).abs() < 1e-6 && w == [1.0, 0.0, 0.0]);
        let (time, _) = at(1.0, 0.0);
        assert!((time - 2.0).abs() < 1e-6);
        let (_, w) = at(0.0, 0.5 * ANIMATION_RANGE.to_radians());
        assert_eq!(w, [0.5, 0.5, 0.0]);
        let (_, w) = at(0.0, -ANIMATION_RANGE.to_radians());
        assert_eq!(w, [0.0, 0.0, 1.0]);
    }
}
