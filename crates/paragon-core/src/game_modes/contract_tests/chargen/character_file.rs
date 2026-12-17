//! The picks kept by the paperdoll as the UI assigns attributes and abilities.

use crate::game_modes::chargen::Picks;

/// When an attribute assignment comes, the paperdoll shall immediately add the points to its kept total (32-bit,
/// wrapping), keep a new one as given, and erase a kept one that comes to 0. [HandleMessage_CharGenAssignAttribute
/// 0x007B70C0: 0x005195F0 at 0x007B7100, 0x007B7107, 0x007B7139, 0x007B7149, 0x0050B600 at 0x007B7158, 0x007B7160]
#[test]
fn an_attribute_assigned_adds_to_its_kept_total_and_a_total_of_0_is_erased() {
    struct Case {
        case: &'static str,
        assigns: &'static [(u32, i32)],
        kept: &'static [(u32, i32)],
    }
    const fn row(case: &'static str, assigns: &'static [(u32, i32)], kept: &'static [(u32, i32)]) -> Case {
        Case { case, assigns, kept }
    }
    #[rustfmt::skip]
    const CASES: [Case; 10] = [
        row("new ones kept as given, 0 and negative too", &[(3, 2), (5, -1), (6, 0)], &[(3, 2), (5, -1), (6, 0)]),
        row("a kept one adds", &[(3, 2), (3, 3)], &[(3, 5)]),
        row("a negative amount takes points back", &[(3, 2), (3, 3), (3, -1)], &[(3, 4)]),
        row("a refund to 0 erases", &[(3, 2), (3, -2)], &[]),
        row("a kept one below 0 stays", &[(4, 1), (4, -3)], &[(4, -2)]),
        row("a kept 0 given 0 more is erased", &[(6, 0), (6, 0)], &[]),
        row("the sum wraps", &[(3, i32::MAX), (3, 1)], &[(3, i32::MIN)]),
        row("a wrap to 0 erases", &[(3, i32::MAX), (3, 1), (3, i32::MIN)], &[]),
        row("unsigned id order", &[(5, 1), (u32::MAX, 4), (2, 3), (4, 2)], &[(2, 3), (4, 2), (5, 1), (u32::MAX, 4)]),
        row("one assignment touches no other", &[(2, 1), (4, 1), (2, 1)], &[(2, 2), (4, 1)]),
    ];
    for Case { case, assigns, kept } in CASES {
        let mut picks = Picks::default();
        for &(attribute, points) in assigns {
            picks.assign_attribute(attribute, points);
        }
        assert_eq!(picks.attributes().collect::<Vec<_>>(), kept, "{case}");
    }
}

/// When an ability assignment comes, the paperdoll shall immediately add a non-negative id once, last, and take back
/// the id a negative one's negation names, the others' order kept. [HandleMessage_CharGenAssignAbility 0x007B8900:
/// 0x007B890D, 0x007B890F, VectorRemoveValue 0x004E9640, VectorContains 0x008663A0 at 0x007B8935, 0x007B8941]
#[test]
fn an_ability_assigned_is_kept_once_in_order_and_a_negative_takes_it_back() {
    struct Case {
        case: &'static str,
        assigns: &'static [i32],
        kept: &'static [u32],
    }
    const fn row(case: &'static str, assigns: &'static [i32], kept: &'static [u32]) -> Case {
        Case { case, assigns, kept }
    }
    const CASES: [Case; 7] = [
        row("each once, in the order first taken", &[9, 5, 9, 7, 5], &[9, 5, 7]),
        row("taken back", &[12, -12], &[]),
        row("taken back, the others' order kept", &[5, 7, 9, -7], &[5, 9]),
        row("taking back one never taken changes nothing", &[5, 9, -8], &[5, 9]),
        row("taken again it goes last", &[9, 5, 7, -5, 5], &[9, 7, 5]),
        row("ability 0 is added once", &[0, 0], &[0]),
        row("i32::MIN takes back its own bits", &[7, i32::MIN], &[7]),
    ];
    for Case { case, assigns, kept } in CASES {
        let mut picks = Picks::default();
        for &ability in assigns {
            picks.assign_ability(ability);
        }
        assert_eq!(picks.abilities(), kept, "{case}");
    }
}
