use super::*;
use crate::input::pick::{Hit, Met, Verdict, pick};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// `UpdateCursor` 0x0070F270's answer over the pick's, a row each (the portrait's creature, the pick, CanMoveTo's
/// answer, the cursor's answer, whether CanMoveTo was asked):
/// - 0x0070F287-0x0070F29B: the answer is built anew each pick, so a pick that met nothing leaves nothing, and no
///   CanMoveTo is asked.
/// - 0x0070F2A7-0x0070F2C0: a portrait's creature is the object over the pick's ground or object, and CanMoveTo is
///   not asked; with no portrait, the object the pick took is the cursor object (0x0070F2B7-0x0070F2C0), unasked
///   too.
/// - 0x0070F2C8-0x0070F2DB: the pick's ground is kept as the record, its own walkable byte as it is, and the ground's
///   walkable flag is CanMoveTo's answer, which is given the point and the record's own byte: a walkable record
///   CanMoveTo refuses stays a walkable record with the flag clear. With no ground record the flag is clear.
#[test]
fn update_cursor_0x0070f270_answers_the_portrait_the_object_or_the_judged_ground() {
    let at = [1.0, 2.0, 3.0];
    let ground = |walkable| Picked::Ground { walkable, at };
    for (portrait, picked, can_move, want, asked) in [
        (None, Picked::Nothing, true, (Picked::Nothing, false), false),
        (Some(9), ground(true), true, (Picked::Object(9), false), false),
        (Some(9), Picked::Object(7), true, (Picked::Object(9), false), false),
        (Some(9), Picked::Nothing, true, (Picked::Object(9), false), false),
        (None, Picked::Object(7), true, (Picked::Object(7), false), false),
        (None, ground(true), false, (ground(true), false), true),
        (None, ground(true), true, (ground(true), true), true),
    ] {
        let mut seen = None;
        let got = update_cursor(portrait, picked, |p, byte| {
            seen = Some((p, byte));
            can_move
        });
        assert_eq!(got, want, "{portrait:?} {picked:?}");
        assert_eq!(seen.is_some(), asked, "{portrait:?} {picked:?}");
        if let Some(seen) = seen {
            assert_eq!(seen, (at, true));
        }
    }
    assert_eq!(
        update_cursor(None, ground(false), |_, byte| byte),
        (ground(false), false)
    );
}

/// 0x0070F2C0: the attribute's value is stored as the cursor object without being looked up: the rule is given no
/// world to ask, and any id the attribute holds that is neither 0 nor -1 comes out as it went in. 0x0070F2A9,
/// 0x0070F2AE: an attribute at 0 or -1 is no portrait's creature, and the pick's record decides.
#[test]
fn update_cursor_0x0070f270_stores_the_attributes_id_unexamined() {
    let id = 0x7FFF_FFF0;
    let portrait = crate::gui::system::targeted_player(i64::from(id));
    assert_eq!(portrait, Some(id));
    assert_eq!(
        update_cursor(portrait, Picked::Nothing, |_, _| false).0,
        Picked::Object(id)
    );
    for value in [0, -1] {
        let portrait = crate::gui::system::targeted_player(value);
        assert_eq!(
            update_cursor(portrait, Picked::Object(7), |_, _| false).0,
            Picked::Object(7)
        );
        assert_eq!(
            update_cursor(portrait, Picked::Nothing, |_, _| false).0,
            Picked::Nothing
        );
    }
}

/// 0x0070F27B before 0x0070F2A2: the pick is made first, so its kept id (+0x6E8) is the object it took even when a
/// portrait's creature then stands for its answer.
#[test]
fn update_cursor_0x0070f270_picks_before_the_portrait_stands_in() {
    let hits = [Hit {
        distance: 1.0,
        met: Met::Object(7),
        selection: false,
    }];
    let mut last = None;
    let picked = pick(&hits, false, &mut last, |_| false, |_| Verdict::Take, |_| true);
    assert_eq!(picked, Picked::Object(7));
    assert_eq!(update_cursor(Some(9), picked, |_, _| false).0, Picked::Object(9));
    assert_eq!(last, Some(7));
}

/// A world with two creatures and a placeable, none highlighted.
fn highlight_world() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let a = w.add(ObjectType::Creature, "a", "a", 0, crate::math::Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", 0, crate::math::Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", 0, crate::math::Vec3::ZERO);
    (w, a, b, p)
}

fn lit(w: &World, id: u32) -> bool {
    w.model_state(id).is_some_and(|o| o.highlighted)
}

/// A creature `c` with a body bag recorded (+0x790), the bag's body-bag flag (+0x600) as given.
fn with_bag(w: &mut World, c: u32, flag: i32) -> u32 {
    let bag = w.add(ObjectType::Placeable, "bag", "bag", 0, crate::math::Vec3::ZERO);
    crate::world::objects::placeables::set_is_body_bag(w, bag, flag);
    w.creature_data_mut(c).corpse.body_bag = Some(bag);
    bag
}

/// 0x0070D70D-0x0070D70F: the same object last highlighted and under the cursor: nothing is called and +0x6F0
/// stays.
#[test]
fn update_highlighted_object_0x0070d6e0_the_same_object_changes_nothing() {
    let (mut w, a, _, _) = highlight_world();
    update_highlighted_object(&mut w, Some(a));
    update_highlighted_object(&mut w, Some(a));
    assert!(lit(&w, a));
    assert_eq!(w.interface().highlighted_object, Some(a));
    // A byte cleared by another hand is not set again: slot 0x1AC is not called for the same object.
    w.model_state_mut(a).unwrap().highlighted = false;
    update_highlighted_object(&mut w, Some(a));
    assert!(!lit(&w, a));
    assert_eq!(w.interface().highlighted_object, Some(a));
}

/// 0x0070D711-0x0070D747: from one object to another, the old one's byte (+0x42D) is cleared, the new one's set,
/// and +0x6F0 names the new.
#[test]
fn update_highlighted_object_0x0070d6e0_moves_the_highlight_to_the_cursor_object() {
    let (mut w, a, b, _) = highlight_world();
    update_highlighted_object(&mut w, Some(a));
    assert!(lit(&w, a));
    assert_eq!(w.interface().highlighted_object, Some(a));
    update_highlighted_object(&mut w, Some(b));
    assert!(!lit(&w, a));
    assert!(lit(&w, b));
    assert_eq!(w.interface().highlighted_object, Some(b));
}

/// 0x0070D723, 0x0070D72F: the cursor on nothing: the old object's byte is cleared and +0x6F0 is -1.
#[test]
fn update_highlighted_object_0x0070d6e0_nothing_under_the_cursor_clears_it() {
    let (mut w, a, _, _) = highlight_world();
    update_highlighted_object(&mut w, Some(a));
    update_highlighted_object(&mut w, None);
    assert!(!lit(&w, a));
    assert_eq!(w.interface().highlighted_object, None);
}

/// 0x0070D713: +0x6F0 naming an object gone (`GetObjectById` null) has nothing cleared; the new object is set and
/// named.
#[test]
fn update_highlighted_object_0x0070d6e0_a_gone_object_is_passed_over() {
    let (mut w, a, b, _) = highlight_world();
    update_highlighted_object(&mut w, Some(a));
    w.destroy(a);
    update_highlighted_object(&mut w, Some(b));
    assert!(lit(&w, b));
    assert_eq!(w.interface().highlighted_object, Some(b));
}

/// 0x0070D70D: +0x6F0 naming an object gone and nothing under the cursor are both null: nothing is done, and +0x6F0
/// keeps the gone object's id.
#[test]
fn update_highlighted_object_0x0070d6e0_a_gone_object_and_nothing_keeps_its_id() {
    let (mut w, a, _, _) = highlight_world();
    update_highlighted_object(&mut w, Some(a));
    w.destroy(a);
    update_highlighted_object(&mut w, None);
    assert_eq!(w.interface().highlighted_object, Some(a));
    // A cursor id that names no object is null too.
    update_highlighted_object(&mut w, Some(a));
    assert_eq!(w.interface().highlighted_object, Some(a));
}

/// `CCObject::SetHighlighted` (0x00694E10) for a placeable: its own byte alone, set and cleared.
#[test]
fn update_highlighted_object_0x0070d6e0_a_placeable_has_its_own_byte() {
    let (mut w, a, b, p) = highlight_world();
    update_highlighted_object(&mut w, Some(p));
    assert!(lit(&w, p));
    assert!(!lit(&w, a) && !lit(&w, b));
    assert_eq!(w.interface().highlighted_object, Some(p));
    update_highlighted_object(&mut w, Some(a));
    assert!(!lit(&w, p));
    assert!(lit(&w, a));
}

/// `CCCreature::SetHighlighted` (0x0069FFB0): the creature's recorded bag (+0x790) that is still a body bag
/// (+0x600) is given the same value, set with the creature and cleared with it; +0x6F0 names the creature, not the
/// bag.
#[test]
fn set_highlighted_0x0069ffb0_a_creatures_body_bag_follows_it() {
    let (mut w, a, b, _) = highlight_world();
    let bag = with_bag(&mut w, a, 1);
    update_highlighted_object(&mut w, Some(a));
    assert!(lit(&w, a) && lit(&w, bag));
    assert_eq!(w.interface().highlighted_object, Some(a));
    update_highlighted_object(&mut w, Some(b));
    assert!(!lit(&w, a) && !lit(&w, bag));
}

/// 0x0069FFD4-0x0069FFDB: a recorded bag no longer a body bag (+0x600 clear) is left as it is, set or clear; and
/// 0x0069FFD2: a recorded bag gone is passed over.
#[test]
fn set_highlighted_0x0069ffb0_a_bag_no_longer_a_body_bag_is_left() {
    let (mut w, a, b, _) = highlight_world();
    let bag = with_bag(&mut w, a, 0);
    update_highlighted_object(&mut w, Some(a));
    assert!(lit(&w, a));
    assert!(!lit(&w, bag), "not set");
    // Lit while a body bag, then no longer one: the creature's clear leaves it lit.
    update_highlighted_object(&mut w, None);
    crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
    update_highlighted_object(&mut w, Some(a));
    assert!(lit(&w, bag));
    crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
    update_highlighted_object(&mut w, Some(b));
    assert!(!lit(&w, a));
    assert!(lit(&w, bag), "not cleared");
    // A bag gone: the creature alone.
    w.destroy(bag);
    update_highlighted_object(&mut w, Some(a));
    assert!(lit(&w, a));
}
