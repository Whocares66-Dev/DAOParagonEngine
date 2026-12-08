//! Rate and per-axis slew for body tilt.

/// The slew's weight: 180 degrees a second for a small distance, 720 for a half turn or more.
pub fn weight(distance: f32) -> f32 {
    let t = (distance.abs() / 180.0).min(1.0);
    180.0 * (1.0 - t) + 720.0 * t
}

/// The distance, degrees, under which an axis is put on its target rather than slewed (the float at 0x00B0F2A4 that
/// `UpdateBodyTilt` 0x006A7AE0 compares each axis's distance with, 0x006A7BAC and 0x006A7C4C).
pub const ON_TARGET: f32 = 1e-6;

/// An axis's step toward its target, degrees (`UpdateBodyTilt` 0x006A7AE0, 0x006A7B86 to 0x006A7CBA): within
/// [`ON_TARGET`] it is put on the target, else it moves toward it by `w * rate * dt`, not past it.
pub fn step(current: f32, target: f32, w: f32, rate: f32, dt: f32) -> f32 {
    let d = target - current;
    if d.abs() < ON_TARGET {
        return target;
    }
    current + d.signum() * (w * rate * dt).min(d.abs())
}

/// The slew's rate factor in movement mode 2, running (`s_bodyTiltRateScaleMode2`, 0x00C021E4: bytes CD CC 4C 3E).
pub const RATE_RUNNING: f32 = 0.2;
/// In movement mode 1, walking (`s_bodyTiltRateScaleMode1`, 0x00C021E8: CD CC 4C 3F).
pub const RATE_WALKING: f32 = 0.8;
/// At rest while a root-motion clip is held (`s_bodyTiltRateScaleRootMotion`, 0x00C021EC: CD CC CC 3D).
pub const RATE_ROOT_MOTION: f32 = 0.1;

/// The creature's movement state (+0xB20, `MovementController::sound_state`) standing: the one state in which a held
/// root-motion clip slows the tilt (`TEST EAX, EAX` at 0x006A7B11).
pub const STATE_STANDING: u8 = 0;
/// Walking (`CMP EAX, 0x1` at 0x006A7B04).
pub const STATE_WALKING: u8 = 1;
/// Running (`CMP EAX, 0x2` at 0x006A7AF7).
pub const STATE_RUNNING: u8 = 2;

/// The slew's rate factor (`UpdateBodyTilt` 0x006A7AE0, 0x006A7AF7 to 0x006A7B26), by the creature's movement state
/// (+0xB20) alone, no speed read: 0.2 running (2), 0.8 walking (1), 0.1 standing (0) with a root-motion clip held
/// (`IsRootMotionClipHeld` 0x00695670, asked only then, 0x006A7B17), 1 otherwise: stopping (3) and a standing turn (4)
/// too, a clip held or not (`JNZ` at 0x006A7B13 keeps the 1 stored at 0x006A7AF3).
///
/// The tilt it slews is read by the exe from the model's quaternion (`AnimBase::GetOrientation` at 0x006A7B35, its yaw
/// at 0x006A7B3F) and written back with that yaw; here [`super::Tilt`] keeps the pitch and roll and the app turns a
/// body node under the creature, whose own transform holds the yaw, so no quaternion is read back or rebuilt.
pub fn rate(state: u8, root_motion_clip_held: bool) -> f32 {
    match state {
        STATE_RUNNING => RATE_RUNNING,
        STATE_WALKING => RATE_WALKING,
        STATE_STANDING if root_motion_clip_held => RATE_ROOT_MOTION,
        _ => 1.0,
    }
}
