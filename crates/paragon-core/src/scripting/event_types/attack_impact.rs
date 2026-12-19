//! script.ldf's `EVENT_TYPE_ATTACK_IMPACT`: a blow or a shot reached its target, told to the attacker's script.

use crate::game::data_arrays::{Int, Object, ObjectsFrom, Vector};
use crate::math::Vec3;
use crate::scripting::events::EventData;

/// Its type number (0x1D).
pub const KIND: i32 = 29;

/// Who struck: the attacker (`SetObject(0, ..)` in `CCCreature::RaiseAttackImpact` 0x006A6080), the projectile's event
/// target (`CProjectile::RaiseAttackImpact` 0x007E87C0).
pub const STRIKER: Object = Object::at(0);
/// The one struck by a swing (`SetObject(1, ..)`, 0x006A6080). Object 1 has a second name, the projectile's:
/// [`STRUCK`].
pub const TARGET: Object = Object::at(1);
/// The ids a shot struck, from object 1, or with no hit list the attack record's target (0x007E87C0, its loop from
/// 0x007E88BD; 0x007E88AA).
pub const STRUCK: ObjectsFrom = ObjectsFrom::at(1);
/// The hand's attack result (`SetInteger(0, ..)`).
pub const RESULT: Int = Int::at(0);
/// The hand's damage effect's id (`SetInteger(1, ..)`).
pub const EFFECT: Int = Int::at(1);
/// A shot's base item, the projectile's +0x4B0 (`SetInteger(2, ..)` at 0x007E8861).
pub const BASE_ITEM: Int = Int::at(2);
/// Where the projectile is (+0x120, `SetVector(0, ..)` at 0x007E8871).
pub const AT: Vector = Vector::at(0);
/// The projectile model's Y axis, the flight's direction (`Quaternion::GetYAxis` 0x004CBD30, `SetVector(1, ..)` at
/// 0x007E889E).
pub const HEADING: Vector = Vector::at(1);

/// `CCCreature::RaiseAttackImpact` (0x006A6080): one hand's blow, creator the attacker, then objects 0 and 1, the
/// target field, ints 0 and 1.
pub fn swing(attacker: u32, target: u32, result: i32, effect: i32) -> EventData {
    let mut e = EventData::new(KIND);
    e.creator = attacker;
    e.data.set(STRIKER, attacker);
    e.data.set(TARGET, target);
    e.target = target;
    e.data.set(RESULT, result);
    e.data.set(EFFECT, effect);
    e
}

/// What a projectile's impact carries (`CProjectile::RaiseAttackImpact` 0x007E87C0), each from the projectile or its
/// attack record.
pub struct Shot<'a> {
    pub projectile: u32,
    pub receiver: u32,
    pub struck: &'a [u32],
    pub result: i32,
    pub effect: i32,
    pub base_item: i32,
    pub at: Vec3,
    pub heading: Vec3,
}

/// Part of `CProjectile::RaiseAttackImpact` (0x007E87C0) (the event it raises): a shot's, creator the projectile and
/// target left unset until delivery; object 0 the receiver, ints 0 to 2, vectors 0 and 1, then the ids struck from
/// object 1.
pub fn projectile(shot: Shot<'_>) -> EventData {
    let mut e = EventData::from_creator(KIND, shot.projectile);
    e.data.set(STRIKER, shot.receiver);
    e.data.set(RESULT, shot.result);
    e.data.set(EFFECT, shot.effect);
    e.data.set(BASE_ITEM, shot.base_item);
    e.data.set(AT, shot.at);
    e.data.set(HEADING, shot.heading);
    e.data.set(STRUCK, shot.struck.to_vec());
    e
}

#[cfg(test)]
mod tests {
    use super::{AT, BASE_ITEM, EFFECT, HEADING, KIND, RESULT, STRIKER, Shot, projectile};
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;

    /// `CProjectile::RaiseAttackImpact` (`0x007E87C0`) leaves `ev->target` at `-1` (`OBJECT_INVALID`) on the
    /// queued event; delivery fills it when running on the receiver.
    #[test]
    fn projectile_impact_leaves_target_unset_until_delivery() {
        let e = projectile(Shot {
            projectile: 10,
            receiver: 20,
            struck: &[30, 31],
            result: 1,
            effect: 2,
            base_item: 3,
            at: Vec3::new(1.0, 2.0, 3.0),
            heading: Vec3::X,
        });
        assert_eq!((e.kind, e.creator, e.target), (KIND, 10, OBJECT_INVALID));
        assert_eq!(e.data.get(STRIKER), 20);
        assert_eq!(e.data.objects(), [20, 30, 31]);
        assert_eq!([RESULT, EFFECT, BASE_ITEM].map(|s| e.data.get(s)), [1, 2, 3]);
        assert_eq!(
            (e.data.get(AT), e.data.get(HEADING)),
            (Vec3::new(1.0, 2.0, 3.0), Vec3::X)
        );
    }
}
