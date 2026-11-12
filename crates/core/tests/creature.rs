//! Contracts of a creature's client update, through core's public API (DAOLib dev/EFFECTS.md, COMBAT.md; the exe's address in each
//! name). A refactor that breaks one changes what scripts read or what is drawn.

mod common;

use paragon_core::script_commands::{
    GET_NAME, SET_LOC_NAME, SET_NAME, SET_STEALTH_ENABLED, UT_GET_NEAREST_OBJECT_BY_TAG,
};
use paragon_core::{ObjectType, World, refresh_shown_in_room, set_shown_in_room, shown_in_room, within_camera_range};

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

/// `SetName` (0x0066BA00, command 276): the object tagged gen00fl_dog gives the party its dog's name (`0066babf`, +0x48C),
/// an object of another tag does not.
#[test]
fn set_name_0x0066ba00_names_the_party_dog() {
    use common::{call, creature, world};
    use paragon_core::Value::{Object as O, String as S};
    use std::sync::Arc;
    let (mut w, area) = world();
    let hero = w.hero();
    let other = creature(&mut w, area, 0, [0.0; 3]);
    call(&mut w, hero, SET_NAME, &[O(other), S(Arc::from("Rex"))]);
    assert_ne!(w.party_state.names.dog, "Rex");
    let dog = w.add(ObjectType::Creature, "gen00fl_dog", "gen00fl_dog", area, [0.0; 3]);
    call(&mut w, hero, SET_NAME, &[O(dog), S(Arc::from("Barkspawn"))]);
    assert_eq!(w.party_state.names.dog, "Barkspawn");
    assert_eq!(call(&mut w, hero, GET_NAME, &[O(dog)]), [S(Arc::from("Barkspawn"))]);
}

/// `GetName` (0x0066BBA0, command 275): the talk-table text of the strref `SetLocName` gave (`0066bc33`, LocString::GetText).
#[test]
fn get_name_0x0066bba0_reads_the_names_strref_text() {
    use common::{creature, world};
    use paragon_core::Value::{Int as I, Object as O, String as S};
    use paragon_core::{Functions, Machine, Op, Script};
    use std::sync::Arc;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let run = |w: &mut paragon_core::World, command: u16, count: u8, args: &[paragon_core::Value]| {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action { command, args: count });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&Talk);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    };
    run(&mut w, SET_LOC_NAME, 2, &[O(c), I(1234)]);
    assert_eq!(run(&mut w, GET_NAME, 1, &[O(c)]), [S(Arc::from("Duncan"))]);
}

/// `GetName` of an area (`GETNAME` 0x0066BBA0, 0x0066BC58): the text of the `.are`'s `Name` LocString (+0x158), not the tag; with
/// no Name the LocString's default, "".
#[test]
fn get_name_of_an_area_is_its_are_name_not_its_tag() {
    use paragon_core::Value::{Object as O, String as S};
    use paragon_core::{Functions, Locals, Machine, Op, Script, area_rules};
    use std::sync::Arc;
    let mut w = World::default();
    let named = area_rules::add_area_object(
        &mut w,
        None,
        "bhm500ar_tower_harrowing",
        "",
        Locals::default(),
        Some(1234),
    );
    let unnamed = area_rules::add_area_object(&mut w, None, "other", "", Locals::default(), None);
    let mut name = |o: u32| {
        let ops = vec![
            Op::Const(O(o)),
            Op::Action {
                command: GET_NAME,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(&mut w);
        f.data = Some(&Talk);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    };
    assert_eq!(name(named), [S(Arc::from("Duncan"))]);
    assert_eq!(name(unnamed), [S(Arc::from(""))]);
}

/// A host with one talk-table string.
struct Talk;

impl paragon_core::Data for Talk {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn ini_value(&self, _: &str, _: &str) -> Option<String> {
        None
    }
    fn string(&self, id: i32) -> Option<String> {
        (id == 1234).then(|| "Duncan".to_string())
    }
}

/// `UT_GetNearestObjectByTag` (0x0066DB20, command 360) is GetNearestObjects over the area's x-sorted list (CALL at
/// 0x0066DC0A): of two matches at one distance the walk meets the upper neighbour first (+1 before -1) and a later equal
/// goes after the first held, so the one on the greater x wins, not the lower id.
#[test]
fn ut_get_nearest_object_by_tag_0x0066db20_breaks_a_tie_by_the_x_sorted_walk() {
    use common::world;
    use paragon_core::Value::{Int as I, Object as O, String as S};
    let (mut w, area) = world();
    let hero = w.hero();
    let lower = w.add(ObjectType::Placeable, "t", "t", area, [-3.0, 0.0, 0.0]);
    let upper = w.add(ObjectType::Placeable, "t", "t", area, [3.0, 0.0, 0.0]);
    assert!(lower < upper);
    let found = common::call(
        &mut w,
        hero,
        UT_GET_NEAREST_OBJECT_BY_TAG,
        &[O(hero), S(std::sync::Arc::from("t")), I(0)],
    );
    assert_eq!(found, [O(upper)]);
}

/// CCCreature::IsWithinCameraRange 0x006A3E80: the camera test, then GetParty (0x006A2CC0) answering 0 returns false (JZ at
/// 0x006A3E99), then the party's sight byte +0xB80.
#[test]
fn is_within_camera_range_0x006a3e80_needs_the_camera_a_party_and_its_sight() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(!within_camera_range(&w, c, true), "not seen by the party");
    w.get_mut(c).unwrap().creature.seen_by_party = true;
    assert!(within_camera_range(&w, c, true));
    assert!(!within_camera_range(&w, c, false));
    let party = w.party();
    w.destroy(party);
    assert!(!within_camera_range(&w, c, true), "no party");
}

/// CCCreature::SetVisible 0x006AA890: only a change of the visible byte does anything (the return at the top), and a change stores
/// the throttle's accumulator for the host (the wake-up -1.0 on a show, `FLD` 0x006AA8B4, 0.0 on a hide, `FLDZ` 0x006AA8AA) in the order made.
#[test]
fn set_visible_0x006aa890_files_each_change_for_the_throttle() {
    let mut w = World::default();
    let c = creature(&mut w);
    paragon_core::set_visible(&mut w, c, true, 0.0, 0.0);
    w.visible_changed.clear();
    paragon_core::set_visible(&mut w, c, true, 0.0, 0.0);
    assert!(w.visible_changed.is_empty(), "as asked already");
    paragon_core::set_visible(&mut w, c, false, 0.0, 0.0);
    paragon_core::set_visible(&mut w, c, true, 0.0, 0.0);
    assert_eq!(w.visible_changed, [(c, false), (c, true)]);
}

/// `CCCreature::RefreshHandItemStealth` 0x006BC420: nothing happens until the client update runs it (the dirty byte +0x7F8 is
/// all `SetStealthEnabled` sets), and the in-party byte read then picks the branch (0x006BC439): a party creature's hand item
/// takes the stealth effect at that tick, and the byte is cleared (0x006BC450).
#[test]
fn refresh_hand_item_stealth_runs_at_the_update_not_at_the_change() {
    let (mut w, area) = common::world();
    let hero = w.hero();
    let item = w.add(paragon_core::ObjectType::Item, "i", "i", area, [0.0; 3]);
    w.get_mut(hero).unwrap().equipped.insert(0, item);
    w.get_mut(hero).unwrap().state.insert("follower_state", 1);
    w.get_mut(hero).unwrap().active = true;
    common::call(
        &mut w,
        hero,
        SET_STEALTH_ENABLED,
        &[paragon_core::Value::Object(hero), paragon_core::Value::Int(1)],
    );
    assert!(
        w.get(item).unwrap().effects.is_empty(),
        "the change itself touches no item"
    );
    paragon_core::refresh_hand_item_stealth(&mut w, hero);
    assert_eq!(w.get(item).unwrap().effects.len(), 1);
    assert!(!w.get(hero).unwrap().creature.timers.stealth_dirty);
}
