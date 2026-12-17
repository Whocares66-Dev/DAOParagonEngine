//! Script-driven ground/object targeting pick event (`GameModeExplore::DeliverTargetEvent` 0x0070D8D0).

use crate::game::data_arrays::{Object, Vector};

/// The picked object, or `OBJECT_INVALID` for ground (`SetObject(0, ..)`, 0x0070D946).
pub const TARGET: Object = Object::at(0);
/// The picked world position (`SetVector(0, ..)`, 0x0070D954).
pub const POINT: Vector = Vector::at(0);
