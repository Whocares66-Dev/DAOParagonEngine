use crate::math::Vec3;
use crate::scripting::commands::names::CHECK_LINE_OF_SIGHT_VECTOR;
use crate::scripting::commands::world::tests_support::tests::Sight;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::game::Data;

/// CheckLineOfSightVector(from, to) run by `caller` over `host`, as a script calls it: what it leaves on the stack.
fn check_line_of_sight_vector(w: &mut World, caller: u32, from: Vec3, to: Vec3, host: Option<&dyn Data>) -> Vec<Value> {
    // Vectors are popped z, y, x and count as one argument each.
    let cells = [from.z, from.y, from.x, to.z, to.y, to.x].map(Value::Float);
    let (ran, stack) = crate::test_support::call_with_data(w, host, caller, CHECK_LINE_OF_SIGHT_VECTOR, &cells, 2);
    ran.unwrap();
    stack
}

const FROM: Vec3 = Vec3::new(1.0, 2.0, 0.5);
const TO: Vec3 = Vec3::new(3.0, 4.0, -1.0);

/// 0x00655D08..0x00655D11: a caller id `GetGameObjectById` (0x005D5840) does not find answers FALSE, no ray cast.
/// 0x00655D1A..0x00655D1E: an area, the module or the party is found, but its slot 0x18 (AsCCObject) answers null:
/// FALSE, no ray cast, though an area's own area id names the module. 0x00655D2B..0x00655D32: `CCObject::Area`
/// (0x00695180) null, the area id naming nothing or an object that is no area: FALSE, no ray cast.
#[test]
fn check_line_of_sight_position_is_false_for_a_caller_that_is_not_in_an_area() {
    let (mut w, area) = world();
    let other = creature(&mut w, area, 0, Vec3::ZERO);
    let host = Sight::new(true);
    // The callers: ids not found, then an area, the module and the party, then a creature in no area.
    for (name, caller) in [
        ("not there", other + 1000),
        ("invalid", OBJECT_INVALID),
        ("an area", area),
        ("the module", w.module()),
        ("the party", w.party()),
    ] {
        assert_eq!(
            check_line_of_sight_vector(&mut w, caller, FROM, TO, Some(&host)),
            [Value::Int(0)],
            "{name}"
        );
    }
    for id in [OBJECT_INVALID, other + 1000, other] {
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.put_in_area(c, id);
        assert_eq!(
            check_line_of_sight_vector(&mut w, c, FROM, TO, Some(&host)),
            [Value::Int(0)],
            "area id {id}"
        );
    }
    assert!(host.rays.borrow().is_empty());
}

/// CHECKLINEOFSIGHTPOSITION (0x00655CA0) raises both vectors by 1.8 m (0x00B0F264)
/// and pushes the ray's verdict. The caller's own position is irrelevant.
#[test]
fn check_line_of_sight_position_casts_eye_to_eye_and_returns_the_verdict() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(50.0, 50.0, 0.0));
    for (clear, want) in [(true, 1), (false, 0)] {
        let host = Sight::new(clear);
        assert_eq!(
            check_line_of_sight_vector(&mut w, c, FROM, TO, Some(&host)),
            [Value::Int(want)]
        );
        assert_eq!(
            host.rays.borrow()[..],
            [(Vec3::new(1.0, 2.0, 2.3), Vec3::new(3.0, 4.0, 1.8_f32 - 1.0))]
        );
    }
}

/// CCArea::LineOfSight (0x0067C3F0) returns true when there is no physics scene.
#[test]
fn check_line_of_sight_position_is_seen_without_collision() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(check_line_of_sight_vector(&mut w, c, FROM, TO, None), [Value::Int(1)]);
}
