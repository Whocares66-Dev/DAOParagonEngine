//! The game's vectors and quaternion: [`Vec2`], [`Vec3`] and [`Quat`], f32 as the exe's, in the game's right-handed,
//! z-up space. Each operation is one the exe has, computed as the exe computes it (its order of sums, where it rounds
//! to a float, its epsilon, what a zero vector gives), and says where: an exe function's address, or for an operation
//! the exe inlines, the instruction of a use of it. Nothing here is a textbook formula where the exe's differs, and
//! nothing is added that the exe lacks: a rule that needs an operation finds the exe's first.
//!
//! Its arithmetic is `f32`. The exe's packed single instructions (`SUBPS`, `ADDPS`, `MULPS`) are plain `f32`
//! arithmetic, and its x87 code is too: the game thread's D3D device is created without D3DCREATE_FPU_PRESERVE
//! (`D3DDriver::ChooseBehaviorFlags` 0x00865610, `CreateDevice` at 0x00865D67), so the x87 rounds every result to 24
//! bits, a double constant included. Sums of products are written in the exe's order. The x87's transcendental
//! instructions (`FSIN`, `FSINCOS`, `FPATAN`, and the CRT's `acos` on them) ignore that precision control and are
//! rounded to a float only at the store: they are taken in `f64` and rounded once, which also keeps them off each
//! platform's float libm, whose last place differs (macOS's `atan2f(0, -1)` is a place under pi's float). Where the exe
//! takes a reciprocal or a reciprocal square root by the processor's estimate with a Newton step (`RCPSS`, `RSQRTSS`),
//! the exact value is used and the function says so.
//!
//! The exe has two vector layouts, `Vector3` (three floats) and `Math::Vector4f` (four, aligned, w 1 for a point), and
//! no two-component one: its 2D code runs the same functions over a copy with z 0 (as `Vector3::AngleBetweenRadians`
//! does at 0x004D4C40) or reads only x and y. [`Vec3`] stands for both layouts' x, y and z, and [`Vec2`] for a vector
//! whose z the exe zeroes or never reads.
//!
//! [`legacy`] holds the one formula still in use that is not the exe's, until its rule is compared with the exe. The
//! app keeps glam for Bevy and converts where it calls the rules.

pub mod angle;
pub mod ease;
pub mod legacy;
mod mat4;
mod quat;
mod vec2;
mod vec3;
pub mod vec4;

pub use mat4::Mat4;
pub use quat::{FROM_TO_DOT_OFFSET, FROM_TO_HALF, FROM_TO_OPPOSITE_DOT, QUAT_NORMALIZE_MIN_SQUARED, Quat};
pub use vec2::Vec2;
pub use vec3::{NO_DIRECTION_SQUARED, NORMALIZE_MIN_LENGTH_SQUARED, Vec3};

/// The exe's tolerance of a near-equality, the float 1e-6: the double at 0x00AE09B0 (bytes `00 00 00 A0 F7 C6 B0 3E`, the
/// float widened) and the floats at 0x00B596B8, 0x00B59720, 0x00B59AB8 and 0x00B0D94C (negated at 0x00B0F380). Its
/// readers cite their instructions (`IsRunSpeed`, `ComputePlayRate`, `FollowPath`, `Quaternion::FromTo` and
/// `SlerpImpl`, `Animation::BlendLength`, the walk smoothing's legs, `IsSegmentClearOfCreatures`, `GetSafeLocation`).
/// `f64` for now only because paragon-core, -audio and -pathfinding still read it as one; math reads it `as f32`.
pub const TOLERANCE: f64 = 1e-6_f32 as f64;
