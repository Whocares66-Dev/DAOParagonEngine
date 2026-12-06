//! An object put at a place by a script's SetPosition: plainly, or safely at the place the area's search finds.

use super::*;
use crate::gui::GameMode;
use crate::scripting::value::OBJECT_INVALID;

#[derive(Debug)]
struct Pops {
    name: &'static str,
    cells: fn(u32) -> Vec<Value>,
    goes_on: bool,
}

/// When a script asks SetPosition(o, v, safe), the object shall pop the object, the vector and the int and push
/// nothing; if a pop fails, then it shall fail the script with nothing moved. [`SETPOSITION` 0x006554B0:
/// `StackPopObject` 0x006554D5, `StackPopVector` 0x006554F7, `StackPopInteger` 0x0065550B, -639 at 0x006554DE; 0 at
/// 0x00655684, 0x0065569F]
#[test]
fn set_position_pops_three_and_a_failed_pop_fails_the_script() {
    #[rustfmt::skip]
    let rows = [
        Pops { name: "a plain move", cells: |c| position_cells(c, Vec3::new(1.0, 2.0, 3.0), false), goes_on: true },
        Pops { name: "a safe move", cells: |c| position_cells(c, Vec3::new(1.0, 2.0, 3.0), true), goes_on: true },
        Pops { name: "an id of nothing", cells: |_| position_cells(9999, Vec3::new(1.0, 2.0, 3.0), true), goes_on: true },
        Pops { name: "no object on top", cells: |_| vec![Value::Int(0), Value::Float(1.0), Value::Float(2.0), Value::Float(3.0), Value::Int(5)], goes_on: false },
        Pops { name: "no vector under the object", cells: |c| vec![Value::Int(0), text("x"), Value::Object(c)], goes_on: false },
        Pops { name: "no int under the vector", cells: |c| vec![text("x"), Value::Float(1.0), Value::Float(2.0), Value::Float(3.0), Value::Object(c)], goes_on: false },
    ];
    for row in rows {
        let (mut w, here) = creating_world();
        let c = object(&mut w, here, ObjectType::Creature, "c", Vec3::ZERO);
        let (ran, stack) = set_position(&mut w, &Ground::finding(false), &(row.cells)(c));
        assert_eq!(ran.is_ok(), row.goes_on, "{}", row.name);
        if row.goes_on {
            assert!(stack.is_empty(), "{}: nothing pushed", row.name);
        } else {
            assert_eq!(position_of(&w, c), Vec3::ZERO, "{}: not moved", row.name);
        }
    }
}

#[derive(Debug)]
struct Plain {
    name: &'static str,
    kind: ObjectType,
    loading: bool,
    safe: bool,
    to: Vec3,
    at: Vec3,
}

/// When a script sets an object's position plainly, or a non-creature's safely, the object shall immediately put it at
/// the vector, a creature on the ground but in the loading mode. [`SETPOSITION` 0x006554B0: the type byte at
/// 0x0065556E, `SetPosition` at 0x00655698; `CCCreature::SetPosition` 0x006B5EF0 -> `SnapToGround` 0x006B1790 outside
/// mode 9]
#[test]
fn a_plain_set_position_puts_the_object_at_the_vector() {
    #[rustfmt::skip]
    let rows = [
        Plain { name: "a creature onto the ground", kind: ObjectType::Creature, loading: false, safe: false, to: Vec3::new(5.0, 5.0, 0.0), at: Vec3::new(5.0, 5.0, GROUND_Z) },
        Plain { name: "a creature while loading", kind: ObjectType::Creature, loading: true, safe: false, to: Vec3::new(6.0, 6.0, 0.0), at: Vec3::new(6.0, 6.0, 0.0) },
        Plain { name: "a placeable plainly", kind: ObjectType::Placeable, loading: false, safe: false, to: Vec3::new(3.0, 4.0, 2.0), at: Vec3::new(3.0, 4.0, 2.0) },
        Plain { name: "a placeable safely: no search", kind: ObjectType::Placeable, loading: false, safe: true, to: Vec3::new(3.0, 4.0, 2.0), at: Vec3::new(3.0, 4.0, 2.0) },
    ];
    for row in rows {
        let (mut w, here) = creating_world();
        let o = object(&mut w, here, row.kind, "o", Vec3::ZERO);
        if row.loading {
            in_mode(&mut w, GameMode::Loading);
        }
        let host = Ground::finding(false);
        let (ran, _) = set_position(&mut w, &host, &position_cells(o, row.to, row.safe));
        assert!(ran.is_ok(), "{}", row.name);
        assert_eq!(position_of(&w, o), row.at, "{}", row.name);
        assert!(
            host.asked.borrow().is_empty(),
            "{}: the safe search not asked",
            row.name
        );
    }
}

#[derive(Debug)]
struct Safe {
    name: &'static str,
    finds: bool,
    at: Vec3,
    root_motion_held: bool,
    syncs_run: bool,
}

/// When a script safely sets a creature's position, the object shall immediately end its syncs, reset its root motion
/// and put it where the area's search found, or change nothing if none was found. [`SETPOSITION` 0x006554B0: answer 1
/// at 0x00655639, sync effects 0x00655643, the rates 0x00655656 and 0x0065565D, `RootMotion::Reset` 0x00A65CF0 at
/// 0x00655671, `SetPosition` at 0x0065567F]
#[test]
fn a_safe_set_position_resets_the_creature_before_placing_it_where_the_search_found() {
    #[rustfmt::skip]
    let rows = [
        Safe { name: "a place found", finds: true, at: SAFE_SPOT, root_motion_held: false, syncs_run: false },
        Safe { name: "nothing found", finds: false, at: Vec3::new(2.0, 2.0, 0.0), root_motion_held: true, syncs_run: true },
    ];
    for row in rows {
        let (mut w, here) = creating_world();
        let c = object(&mut w, here, ObjectType::Creature, "c", Vec3::new(2.0, 2.0, 0.0));
        let partner = object(&mut w, here, ObjectType::Creature, "p", Vec3::new(3.0, 2.0, 0.0));
        synced(&mut w, c, partner);
        holding_root_motion(&mut w, c);
        assert!(
            set_position(
                &mut w,
                &Ground::finding(row.finds),
                &position_cells(c, Vec3::new(9.0, 9.0, 0.0), true)
            )
            .0
            .is_ok()
        );
        assert_eq!(position_of(&w, c), row.at, "{}", row.name);
        assert_eq!(holds_root_motion(&w, c), row.root_motion_held, "{}", row.name);
        assert_eq!(
            (sync_runs(&w, c), sync_runs(&w, partner)),
            (row.syncs_run, row.syncs_run),
            "{}",
            row.name
        );
    }
}

/// When a script sets a creature's position plainly, the object shall never end its sync or reset its root motion.
/// [`SETPOSITION` 0x006554B0: 0x00655698 reached without 0x00655656, 0x0065565D or 0x00655671]
#[test]
fn a_plain_set_position_keeps_the_syncs_and_the_root_motion() {
    let (mut w, here) = creating_world();
    let c = object(&mut w, here, ObjectType::Creature, "c", Vec3::new(2.0, 2.0, 0.0));
    let partner = object(&mut w, here, ObjectType::Creature, "p", Vec3::new(3.0, 2.0, 0.0));
    synced(&mut w, c, partner);
    holding_root_motion(&mut w, c);
    assert!(
        set_position(
            &mut w,
            &Ground::finding(true),
            &position_cells(c, Vec3::new(9.0, 9.0, 0.0), false)
        )
        .0
        .is_ok()
    );
    assert_eq!(position_of(&w, c), Vec3::new(9.0, 9.0, GROUND_Z));
    assert!(sync_runs(&w, c) && sync_runs(&w, partner));
    assert!(holds_root_motion(&w, c));
}

/// If a script sets the position of a creature in no area safely, then the object shall immediately leave it where it
/// stands, no search taken and its root motion kept; the plain form moves it. [`SETPOSITION` 0x006554B0:
/// `CCObject::Area` null at 0x0065558E]
#[test]
fn a_safe_set_position_of_a_creature_in_no_area_moves_nothing() {
    let (mut w, _) = creating_world();
    let c = object(
        &mut w,
        OBJECT_INVALID,
        ObjectType::Creature,
        "c",
        Vec3::new(2.0, 2.0, 0.0),
    );
    holding_root_motion(&mut w, c);
    let host = Ground::finding(true);
    assert!(
        set_position(&mut w, &host, &position_cells(c, Vec3::new(9.0, 9.0, 0.0), true))
            .0
            .is_ok()
    );
    assert_eq!(position_of(&w, c), Vec3::new(2.0, 2.0, 0.0));
    assert!(host.asked.borrow().is_empty());
    assert!(holds_root_motion(&w, c));
    assert!(
        set_position(&mut w, &host, &position_cells(c, Vec3::new(9.0, 9.0, 1.0), false))
            .0
            .is_ok()
    );
    let at = position_of(&w, c);
    assert_eq!((at.x, at.y), (9.0, 9.0));
}

/// If SetPosition is asked of an area, the module or the party, then the object shall immediately move nothing, in
/// either form. [`SETPOSITION` 0x006554B0: `GetGameObjectById` 0x0065551F, the cast at 0x00655535 null at 0x00655539]
#[test]
fn set_position_moves_no_area_module_or_party() {
    let (mut w, here) = creating_world();
    let (module, party) = (w.module(), w.party());
    for o in [here, module, party] {
        for safe in [false, true] {
            let before = position_of(&w, o);
            assert!(
                set_position(
                    &mut w,
                    &Ground::finding(true),
                    &position_cells(o, Vec3::new(4.0, 4.0, 4.0), safe)
                )
                .0
                .is_ok()
            );
            assert_eq!(position_of(&w, o), before, "{o:#x} safe {safe}");
        }
    }
}

#[derive(Debug)]
struct Formation {
    name: &'static str,
    party_byte: bool,
    /// The spot asked, off the controlled creature's own.
    off: Vec3,
    searched_at_the_spot: bool,
}

/// When a script safely sets a party member onto the controlled creature's spot (xy within 0.1 m), the object shall
/// immediately ask the area's search at its formation spot instead. [`SETPOSITION` 0x006554B0: `InPartyByte`
/// 0x0069F140, 0x006A7D30, 0x006555E1, 0x006555F9]
#[test]
fn a_party_member_set_onto_the_controlled_spot_is_searched_for_at_its_formation_spot() {
    #[rustfmt::skip]
    let rows = [
        Formation { name: "no party byte", party_byte: false, off: Vec3::ZERO, searched_at_the_spot: true },
        Formation { name: "a member, its z apart", party_byte: true, off: Vec3::new(0.05, 0.0, 3.0), searched_at_the_spot: false },
        Formation { name: "a member 0.1 m off", party_byte: true, off: Vec3::new(0.1, 0.0, 0.0), searched_at_the_spot: true },
    ];
    for row in rows {
        let (mut w, here) = creating_world();
        let leader = position_of(&w, controlled_creature(&w));
        let c = object(&mut w, here, ObjectType::Creature, "c", Vec3::ZERO);
        if row.party_byte {
            party_byte(&mut w, c);
        }
        let host = Ground::finding(true);
        let to = leader + row.off;
        assert!(set_position(&mut w, &host, &position_cells(c, to, true)).0.is_ok());
        let asked = host.asked.borrow().last().copied().expect("searched");
        if row.searched_at_the_spot {
            assert_eq!(asked, to, "{}", row.name);
        } else {
            let d = (asked.x - leader.x).powi(2) + (asked.y - leader.y).powi(2);
            assert!(d >= 0.01, "{}: {asked:?}", row.name);
        }
    }
}
