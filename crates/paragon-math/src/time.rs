//! Millisecond / second conversion constants and helpers matching the exe's exact IEEE-754 widths.

/// The double 1000.0 at 0x00AEBC00 (`CCCreature::UpdateMovement` 0x006BB890, at 0x006BB8B3).
pub const MS_PER_SECOND: f32 = 1000.0;

/// The double at 0x00AE7118, by which the engine makes seconds of milliseconds: its bytes are 0x3F50624DE0000000, the
/// float 0.001 widened (0.0010000000474974513), not the double nearest 0.001, so some whole milliseconds round to the
/// float above the one 0.001 would give (5 ms is 0x3BA3D70B).
pub const SECONDS_PER_MS: f64 = 0.001_f32 as f64;

/// The whole milliseconds of a time in seconds, as `CCCreature::UpdateMovement` (0x006BB890) makes the client update's:
/// the double 1000.0 at 0x00AEBC00, multiplied at 0x006BB8B3, then `ftol` at 0x006BB8B9 (truncated toward zero). The
/// product is a float's: the device is created without D3DCREATE_FPU_PRESERVE (`D3DDriver::ChooseBehaviorFlags`
/// 0x00865610, `CreateDevice` at 0x00865D67), so the game thread's x87 rounds every result to 24 bits; the float 0.033
/// is 33 ms. `LookAt::Update` (0x006CAF44) and `AnimClip::GetLengthMs` (0x00A38ED0) make theirs so too.
pub fn ms_of(secs: f32) -> f32 {
    (secs * MS_PER_SECOND).trunc()
}

/// The seconds of an update's milliseconds as `CCCreature::Update` (0x006BE4B0) makes them at 0x006BE5A1-0x006BE5BE
/// (`FILD` the ms, `FSTP float`, `FMUL double [0x00AE7118]`, `FSTP float`), and `UpdateThreatTable` (0x006AB620) at
/// 0x006AB6A3: the milliseconds as a float, times the double 0.001, rounded to a float.
pub fn secs_of_ms(ms: f32) -> f32 {
    (f64::from(ms) * SECONDS_PER_MS) as f32
}

/// Sentinel returned by `GetNodeLengthByName` (0x00A5EE50) when a named animation row is not in any tree (`-1000` ms).
pub const MISSING_NODE_MS: i32 = -1000;

/// `AnimBase::GetNodeLengthById` (0x00A5F7A0): the length in ms of the clip an animation row plays.
pub fn get_node_length_by_id(row: i32, own_seconds: Option<f32>, has_anim_name: bool) -> i32 {
    if row == 0 {
        return 0;
    }
    match own_seconds {
        Some(seconds) => ms_of(seconds) as i32,
        None if has_anim_name => MISSING_NODE_MS,
        None => 0,
    }
}
