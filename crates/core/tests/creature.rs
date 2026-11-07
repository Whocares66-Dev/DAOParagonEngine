//! Contracts of a creature's client update, through core's public API (DAOLib dev/EFFECTS.md, COMBAT.md; the exe's address in each
//! name). A refactor that breaks one changes what scripts read or what is drawn.

use paragon_core::{ObjectType, World, refresh_shown_in_room, set_shown_in_room, shown_in_room};

fn creature(w: &mut World) -> u32 {
    w.add(ObjectType::Creature, "c", "c", w.module(), [0.0; 3])
}

/// CCCreature::RefreshIsInParty 0x006BD4D0 (0x006BD591-0x006BD5D0), CRoom::GetDarknessLevel 0x005D33E0: an automatic creature's
/// shown-in-room flag is on exactly when it has a room whose darkness is below 0.7; a room seen before (0.7) and one never seen
/// (1.0) show nothing, and a creature with no room is not shown.
#[test]
fn refresh_is_in_party_shows_a_creature_in_a_room_below_point_seven() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(!shown_in_room(&w, c), "the constructor's flag is 0 (0x006998B3)");
    for (darkness, shown) in [
        (Some(0.0), true),
        (Some(0.69), true),
        (Some(0.7), false),
        (Some(1.0), false),
        (None, false),
    ] {
        refresh_shown_in_room(&mut w, c, darkness);
        assert_eq!(shown_in_room(&w, c), shown, "darkness {darkness:?}");
    }
}

/// CCCreature::SetShownInRoom 0x006A0EA0: a creature turned on stores the throttle's wake-up value, so the host is told only of the
/// change to on; the same value again changes nothing.
#[test]
fn set_shown_in_room_answers_only_a_change_to_on() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(set_shown_in_room(&mut w, c, true));
    assert!(!set_shown_in_room(&mut w, c, true));
    assert!(!set_shown_in_room(&mut w, c, false));
    assert!(set_shown_in_room(&mut w, c, true));
    assert!(!refresh_shown_in_room(&mut w, c, Some(0.0)));
}

/// CCCreature::GetShownInRoom 0x006A0E70: the flag, and a stealthed creature outside the party is not shown in a room in view.
#[test]
fn get_shown_in_room_hides_a_stealthed_creature_outside_the_party() {
    let mut w = World::default();
    let hero = w.hero();
    let other = creature(&mut w);
    for c in [hero, other] {
        w.get_mut(c).unwrap().state.insert("stealth", 1);
        set_shown_in_room(&mut w, c, true);
    }
    assert!(shown_in_room(&w, hero));
    assert!(!shown_in_room(&w, other));
}
