//! Script-driven ground/object targeting pick event (`GameModeExplore::DeliverTargetEvent` 0x0070D8D0).

use crate::game::data_arrays::{Object, Vector};
use crate::math::Vec3;
use crate::scripting::events::EventData;

/// The picked object, or `OBJECT_INVALID` for ground (`SetObject(0, ..)`, 0x0070D946).
pub const TARGET: Object = Object::at(0);
/// The picked world position (`SetVector(0, ..)`, 0x0070D954).
pub const POINT: Vector = Vector::at(0);

/// `GameModeExplore::DeliverTargetEvent` (0x0070D8D0): `kind` the request's event id, creator the controlled
/// creature, target `receiver`, object 0 `target`, vector 0 `point`.
pub fn pick(kind: i32, creator: u32, receiver: u32, target: u32, point: Vec3) -> EventData {
    let mut e = EventData::new(kind);
    e.creator = creator;
    e.target = receiver;
    e.data.set(TARGET, target);
    e.data.set(POINT, point);
    e
}
