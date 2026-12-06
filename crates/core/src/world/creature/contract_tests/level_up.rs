//! The creature's requirements: whether it can level up, from the points its properties hold
//! (`CCCreature::UpdateCanLevelUp`).

use super::*;
use crate::gui::interface_queues::take_level_up_notices;
use crate::scripting::commands::names::{GET_CAN_LEVEL_UP, SET_CAN_LEVEL_UP};

/// The level-up points' three ids, in the order a case gives their bases.
const POINTS: [i32; 3] = [ATTRIBUTE_POINTS, SKILL_POINTS, TALENT_POINTS];

/// A case of the flag: the attribute, skill and talent points, the points rows missing, the flag GetCanLevelUp answers.
struct Flag {
    name: &'static str,
    points: [f32; 3],
    missing: &'static [i32],
    flag: i32,
}

fn flag(name: &'static str, points: [f32; 3], missing: &'static [i32], flag: i32) -> Flag {
    Flag {
        name,
        points,
        missing,
        flag,
    }
}

/// When SetCanLevelUp runs on a creature, the creature shall immediately make GetCanLevelUp answer whether its
/// attribute, skill and talent points' totals add to more than 0, a missing one counting 0.
/// [`CCCreature::UpdateCanLevelUp` 0x006ACA10 (FLDZ at 0x006ACA68, 0x006ACAB4, 0x006ACB0C), SetCanLevelUp 0x00662EA0,
/// GetCanLevelUp 0x0066B8A0]
#[test]
fn the_level_up_flag_is_whether_the_points_add_to_more_than_0() {
    #[rustfmt::skip]
    let cases = [
        flag("an attribute point", [1.0, 0.0, 0.0], &[], 1),
        flag("a skill point", [0.0, 1.0, 0.0], &[], 1),
        flag("a talent point", [0.0, 0.0, 1.0], &[], 1),
        flag("none", [0.0, 0.0, 0.0], &[], 0),
        flag("a negative sum", [2.0, -3.0, 0.0], &[], 0),
        flag("the others alone where one is missing", [0.0, 2.0, 0.0], &[ATTRIBUTE_POINTS], 1),
        flag("none of them held", [0.0, 0.0, 0.0], &POINTS, 0),
    ];
    for case in cases {
        let (mut w, area) = points_world(case.missing);
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for (p, v) in POINTS.into_iter().zip(case.points) {
            set(&mut w, c, p, BASE, v);
        }
        call(&mut w, c, SET_CAN_LEVEL_UP, &[O(c), I(0)]);
        assert_eq!(int(&mut w, c, GET_CAN_LEVEL_UP, &[O(c)]), case.flag, "{}", case.name);
    }
}

/// Whether a case's creature is a member of the active party.
#[derive(Clone, Copy, PartialEq)]
enum Membership {
    Member,
    Stranger,
}

/// A case of the alerts: the creature's membership, the attribute points given before each SetCanLevelUp, the notices
/// of the last.
struct Alerted {
    name: &'static str,
    membership: Membership,
    points: &'static [f32],
    notices: &'static [bool],
}

fn alerted(name: &'static str, membership: Membership, points: &'static [f32], notices: &'static [bool]) -> Alerted {
    Alerted {
        name,
        membership,
        points,
        notices,
    }
}

/// When the level-up flag changes, the creature shall immediately tell the party's alerts once: the new flag for a
/// member of the active party, false for any other. [`UpdateCanLevelUp` 0x006ACA10 (JZ at 0x006ACB4A,
/// 0x006ACB4C..0x006ACBB5, IsInParty 0x00631830), `Notifications::SetLevelUp`]
#[test]
fn a_change_of_the_level_up_flag_tells_the_alerts() {
    use Membership::{Member, Stranger};
    #[rustfmt::skip]
    let cases = [
        alerted("a member can level up", Member, &[1.0], &[true]),
        alerted("anyone else: false", Stranger, &[1.0], &[false]),
        alerted("unchanged: nothing", Member, &[1.0, 2.0], &[]),
        alerted("the flag cleared: false", Member, &[1.0, 0.0], &[false]),
        alerted("never set: nothing", Member, &[0.0], &[]),
    ];
    for case in cases {
        let (mut w, area) = points_world(&[]);
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        if case.membership == Member {
            joins_party(&mut w, c);
        }
        for &p in case.points {
            take_level_up_notices(&mut w);
            set(&mut w, c, ATTRIBUTE_POINTS, BASE, p);
            call(&mut w, c, SET_CAN_LEVEL_UP, &[O(c), I(0)]);
        }
        let told: Vec<bool> = take_level_up_notices(&mut w)
            .into_iter()
            .filter(|n| n.0 == c)
            .map(|n| n.1)
            .collect();
        assert_eq!(told, case.notices, "{}", case.name);
    }
}
