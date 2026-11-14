//! The game's vectors and quaternion: [`Vec2`], [`Vec3`] and [`Quat`], f32 as the exe's, in the game's right-handed, z-up
//! space. Each operation is one the exe has, computed as the exe computes it (its order of sums, where it rounds to a
//! float, its epsilon, what a zero vector gives), and says where: an exe function's address, or for an operation the exe
//! inlines, the instruction of a use of it. Nothing here is a textbook formula where the exe's differs, and nothing is
//! added that the exe lacks: a rule that needs an operation finds the exe's first.
//!
//! The exe's packed single instructions (`SUBPS`, `ADDPS`, `MULPS`) are plain `f32` arithmetic. Its x87 code keeps a result
//! in the register until it stores it, and how wide the register rounds is the thread's precision control: the operations
//! written here for these types are `f32` arithmetic in the exe's order of operations, and a function carried over from an
//! earlier reading keeps that reading's widths (some hold a sum in `f64` up to the exe's float store). Where the exe takes
//! a reciprocal or a reciprocal square root by the processor's estimate with a Newton step (`RCPSS`, `RSQRTSS`), the exact
//! value is used and the function says so.
//!
//! The exe has two vector layouts, `Vector3` (three floats) and `Math::Vector4f` (four, aligned, w 1 for a point), and no
//! two-component one: its 2D code runs the same functions over a copy with z 0 (as `Vector3::AngleBetweenRadians` does at
//! 0x004D4C40) or reads only x and y. [`Vec3`] stands for both layouts' x, y and z, and [`Vec2`] for a vector whose z the
//! exe zeroes or never reads.
//!
//! [`legacy`] holds the formulas rules were written with before these types existed and that are not the exe's. The app
//! keeps glam for Bevy and converts where it calls the rules.

pub mod angle;
pub mod legacy;
mod quat;
mod vec2;
mod vec3;

pub use quat::{
    FROM_TO_DOT_OFFSET, FROM_TO_HALF, FROM_TO_OPPOSITE_DOT, FROM_TO_OPPOSITE_TOLERANCE, QUAT_NORMALIZE_MIN_SQUARED,
    Quat, SLERP_NEAR,
};
pub use vec2::Vec2;
pub use vec3::{NO_DIRECTION_SQUARED, NORMALIZE_MIN_LENGTH_SQUARED, Vec3};
