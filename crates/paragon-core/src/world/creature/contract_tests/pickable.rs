//! The creature's requirements: whether the player may pick it (`CCCreature::IsPickable` 0x006BA810, slot 0x190), which
//! the party bar and the floating stats read.

use super::*;
use crate::world::creature::pickable::is_pickable;

/// Whenever the interface asks whether a creature may be picked, the creature shall immediately answer yes for an
/// interactive one out of stealth and for any member of the active party.
/// [CCCreature::IsPickable 0x006BA810: +0x42C at 0x006BA817, stealth +0x7F0, the in-party byte +0x4F8, 0x006BA822 to
/// 0x006BA82F]
#[test]
fn a_creature_is_pickable_when_interactive_and_unseen_or_in_the_party() {
    struct Case {
        name: &'static str,
        member: bool,
        stealth: i32,
        interactive: i32,
        pickable: bool,
    }
    let case = |name, member, stealth, interactive, pickable| Case {
        name,
        member,
        stealth,
        interactive,
        pickable,
    };
    let cases = [
        case("an outsider", false, 0, 1, true),
        case("an outsider in stealth", false, 1, 1, false),
        case("an outsider not interactive", false, 0, 0, false),
        case("an outsider in stealth, not interactive", false, 1, 0, false),
        case("a member", true, 0, 1, true),
        case("a member not interactive", true, 0, 0, true),
        case("a member in stealth", true, 1, 1, true),
        case("a member in stealth, not interactive", true, 1, 0, true),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 1, Vec3::ZERO);
        if c.member {
            joins_party(&mut w, it);
        }
        template_field(&mut w, it, "creature.concealment.stealth_mode", c.stealth);
        template_field(&mut w, it, "interaction.interactive", c.interactive);
        assert_eq!(is_pickable(&w, it), c.pickable, "{}", c.name);
    }
}
