use crate::math::Vec3;
use crate::scripting::commands::names::CHECK_LINE_OF_SIGHT_VECTOR;
use crate::scripting::commands::world::tests_support::tests::Sight;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{creature, world};
use crate::world::World;
use crate::world::game::Data;
use std::sync::Arc;

/// CheckLineOfSightVector(from, to) run by `caller` over `host`, as a script calls it: what it leaves on the stack.
fn check_line_of_sight_vector(w: &mut World, caller: u32, from: Vec3, to: Vec3, host: Option<&dyn Data>) -> Vec<Value> {
    let mut ops = Vec::new();
    for v in [to, from] {
        ops.extend(v.to_array().map(|c| Op::Const(Value::Float(c))));
    }
    ops.push(Op::Action {
        command: CHECK_LINE_OF_SIGHT_VECTOR,
        args: 2,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = host.unwrap_or(&crate::game::NO_TABLES);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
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

/// 0x00655D34..0x00655D5E: the ray runs from the first vector popped to the second, each z raised by 1.8 (the float
/// at 0x00B0F264, `EYE_HEIGHT`), its x and y as given.
#[test]
fn check_line_of_sight_position_casts_from_the_first_vector_raised_to_the_eyes() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::new(50.0, 50.0, 0.0));
    let host = Sight::new(true);
    check_line_of_sight_vector(&mut w, c, FROM, TO, Some(&host));
    let eye = crate::game::combat::perception::EYE_HEIGHT;
    assert_eq!(
        host.rays.borrow()[..],
        [(
            Vec3::new(FROM.x, FROM.y, FROM.z + eye),
            Vec3::new(TO.x, TO.y, TO.z + eye)
        )]
    );
}

/// 0x00655D63..0x00655D72: LineOfSight's boolean pushed as an int, 1 clear and 0 blocked.
#[test]
fn check_line_of_sight_position_answers_the_rays_verdict() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for (clear, want) in [(true, 1), (false, 0)] {
        let host = Sight::new(clear);
        assert_eq!(
            check_line_of_sight_vector(&mut w, c, FROM, TO, Some(&host)),
            [Value::Int(want)]
        );
        assert_eq!(host.rays.borrow().len(), 1);
    }
}

/// Where the host has no collision (`Data::line_of_sight` None), a caller in an area is answered seen.
#[test]
fn check_line_of_sight_position_is_seen_without_collision() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(check_line_of_sight_vector(&mut w, c, FROM, TO, None), [Value::Int(1)]);
}
