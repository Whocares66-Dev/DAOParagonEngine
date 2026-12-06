//! The conversation's requirements: who a tag names, a line's speaker and listener, a switch's and a cut's object
//! (`Conversation::ResolveObjectTag` 0x007F2D80, `LineSpeaker` 0x007F0210, `LineListener` 0x007F02F0,
//! `CCObject::FindNearestByTag` 0x006973B0).

use super::*;
use crate::conversation::ambient::end_entry_look_ats;
use crate::conversation::tags::{
    PLAYER_TAG, find_nearest_by_tag, listener_of, resolve_object_tag, resolve_object_tag_at, speaker_of,
};
use crate::game::party::membership::{ACTIVE, leader, members, set_follower_state};

/// A world with an area, the owner `o` at the origin and the conversation's other party `p` 10 m off: (world, area,
/// owner, other party).
fn talk_world() -> (World, u32, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let other = world.add(ObjectType::Creature, "p", "p", area, Vec3::new(10.0, 0.0, 0.0));
    (world, area, owner, other)
}

/// A world for the party forms: an owner, one follower tagged `follower` in the active party after the hero, and a
/// creature beside the owner carrying each of `decoys` as its tag, which an object's tag finds. Answers (world, owner,
/// follower, decoys).
fn party_world(decoys: &[&str]) -> (World, u32, u32, Vec<u32>) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
    let follower = world.add(ObjectType::Creature, "follower", "f", area, Vec3::new(50.0, 0.0, 0.0));
    set_follower_state(&mut world, follower, ACTIVE);
    let ids = decoys
        .iter()
        .map(|tag| world.add(ObjectType::Creature, tag, "d", area, Vec3::new(1.0, 0.0, 0.0)))
        .collect();
    (world, owner, follower, ids)
}

/// Who a test row expects: the owner, the other party, the leader, the party's follower, a guard of the row's world, or
/// none.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Who {
    Owner,
    Other,
    Leader,
    Follower,
    Guard,
    FarGuard,
    Nobody,
}

// ---- Speaker and listener.

/// When a line is played, the conversation shall immediately take as its speaker the active object its speaker tag names,
/// or the owner where the tag names none. [LineSpeaker 0x007F0210: 0x007F0244, 0x007F0289, 0x007F02B4, 0x007F02B9]
#[test]
fn a_lines_speaker_is_the_active_object_of_its_tag_or_the_owner() {
    /// (case, the speaker tag, the guard (1 m) active, a second guard 5 m off, who speaks)
    struct Case(&'static str, &'static str, bool, bool, Who);
    const CASES: [Case; 9] = [
        Case("no tag: the owner", "", true, false, Who::Owner),
        Case("OWNER", "OWNER", true, false, Who::Owner),
        Case("PLAYER: the party's leader", "PLAYER", true, false, Who::Leader),
        Case("a tag: its object", "guard", true, false, Who::Guard),
        Case(
            "a tag whose one object is inactive: the owner",
            "guard",
            false,
            false,
            Who::Owner,
        ),
        Case(
            "the nearer inactive, the farther active: the farther",
            "guard",
            false,
            true,
            Who::FarGuard,
        ),
        Case("a tag found by none: the owner", "nobody", true, false, Who::Owner),
        Case(
            "'owner' is a tag like any, found by none",
            "owner",
            true,
            false,
            Who::Owner,
        ),
        Case(
            "HENCHMAN_7 past the party: the owner",
            "HENCHMAN_7",
            true,
            false,
            Who::Owner,
        ),
    ];
    for Case(case, tag, active, second, who) in CASES {
        let (mut world, area, owner, _) = talk_world();
        let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(1.0, 0.0, 0.0));
        world.activity_mut(guard).unwrap().active = active;
        let far = second.then(|| world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(5.0, 0.0, 0.0)));
        // An object of an empty tag, which no tag names.
        world.add(ObjectType::Creature, "", "u", area, Vec3::new(0.5, 0.0, 0.0));
        let expected = match who {
            Who::Owner => owner,
            Who::Leader => leader(world.party_state()),
            Who::Guard => guard,
            Who::FarGuard => far.unwrap(),
            Who::Other | Who::Follower | Who::Nobody => unreachable!("{case}"),
        };
        assert_eq!(speaker_of(&world, owner, tag), expected, "{case}");
    }
}

/// When a line's listener is asked, the conversation shall immediately answer the active object its listener tag names
/// near the owner, or the conversation's other party where the tag names none. [LineListener 0x007F02F0: 0x007F0324,
/// 0x007F0362, 0x007F0369, 0x007F0394, 0x007F0399]
#[test]
fn a_lines_listener_is_the_active_object_of_its_tag_or_the_other_party() {
    /// (case, the listener tag, the guard near the owner active, the conversation has an other party, who listens)
    struct Case(&'static str, &'static str, bool, bool, Who);
    const CASES: [Case; 8] = [
        Case("OWNER", "OWNER", true, true, Who::Owner),
        Case("PLAYER: the leader", PLAYER_TAG, true, true, Who::Leader),
        Case(
            "a tag: its object nearest the owner, not the other party",
            "guard",
            true,
            true,
            Who::Guard,
        ),
        Case(
            "a tag whose object is inactive: the other party",
            "guard",
            false,
            true,
            Who::Other,
        ),
        Case(
            "a tag found by none: the other party, not the owner",
            "nobody",
            true,
            true,
            Who::Other,
        ),
        Case("no tag: the other party", "", true, true, Who::Other),
        Case("no tag and no other party: none", "", true, false, Who::Nobody),
        Case(
            "a tag found by none and no other party: none",
            "nobody",
            true,
            false,
            Who::Nobody,
        ),
    ];
    for Case(case, tag, active, has_other, who) in CASES {
        let (mut world, area, owner, other) = talk_world();
        let guard = world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(1.0, 0.0, 0.0));
        world.activity_mut(guard).unwrap().active = active;
        // Another active guard beside the other party, farther from the owner, where the near one is active.
        if active {
            world.add(ObjectType::Creature, "guard", "g", area, Vec3::new(9.0, 0.0, 0.0));
        }
        world.add(ObjectType::Creature, "", "u", area, Vec3::new(0.5, 0.0, 0.0));
        let other = if has_other { other } else { OBJECT_INVALID };
        let expected = match who {
            Who::Owner => owner,
            Who::Other => other,
            Who::Leader => leader(world.party_state()),
            Who::Guard => guard,
            Who::Nobody => OBJECT_INVALID,
            Who::Follower | Who::FarGuard => unreachable!("{case}"),
        };
        assert_eq!(listener_of(&world, owner, tag, other), expected, "{case}");
    }

    // A conversation's line: the listener no tag finds is the other party it was opened with.
    let mut first = npc(10, &[]);
    first.as_mut().unwrap().listener = "nobody".into();
    let s = Stage::new(file(vec![first], &[0]));
    let conversation = Conversation::open(Arc::clone(&s.library.0["talk"]), s.owner, 77);
    assert_eq!(conversation.listener_of(&s.world, 0), 77);
}

// ---- The tag's forms.

/// When a tag is OWNER or PLAYER, the conversation shall immediately name the owner given or the party's leader, never an
/// object carrying that tag. [ResolveObjectTag 0x007F2D80: 0x007F2DBF, 0x007F2DC8, 0x007F2DD8, 0x007F2DEC]
#[test]
fn owner_and_player_name_the_owner_and_the_leader() {
    let (mut world, owner, _, decoys) = party_world(&["OWNER", PLAYER_TAG]);
    let area = world.place(decoys[0]).unwrap().area;
    let sign = world.add(ObjectType::Placeable, "sign", "s", area, Vec3::ZERO);
    let hero = leader(world.party_state());
    // (case, the tag, the owner given, who it names)
    let rows = [
        ("OWNER: a creature owner", "OWNER", owner, Some(owner)),
        ("OWNER: a placeable owner", "OWNER", sign, Some(sign)),
        ("OWNER: no owner, its -1", "OWNER", OBJECT_INVALID, Some(OBJECT_INVALID)),
        (
            "PLAYER: the leader, not the creature tagged PLAYER",
            PLAYER_TAG,
            owner,
            Some(hero),
        ),
    ];
    for (case, tag, given, names) in rows {
        assert_eq!(resolve_object_tag(&world, tag, given, false), names, "{case}");
        assert!(!names.is_some_and(|n| decoys.contains(&n)), "{case}");
    }
}

/// When a tag of ten units or more begins `HENCH:`, the conversation shall immediately name the first active party member
/// after the leader whose tag is the rest, or none. [ResolveObjectTag 0x007F2D80: 0x007F2E38, 0x007F2E49, 0x007F2E55,
/// 0x007F2E70..0x007F2EB3, 0x007F2EDA..0x007F2EF1]
#[test]
fn a_hench_colon_tag_names_a_party_member_after_the_leader() {
    let (world, owner, follower, _) = party_world(&["stranger"]);
    let hero_tag = world.get(leader(world.party_state())).unwrap().tag.clone();
    // (case, the tag, the owner, the index a cut gives, who it names)
    let rows = [
        ("a member's tag", "HENCH:follower".to_string(), owner, 0, Some(follower)),
        (
            "the leader at place 0 passed over",
            format!("HENCH:{hero_tag}"),
            owner,
            0,
            None,
        ),
        (
            "the owner's own tag found",
            "HENCH:follower".to_string(),
            follower,
            0,
            Some(follower),
        ),
        (
            "no member of the tag: none, not its object",
            "HENCH:stranger".to_string(),
            owner,
            0,
            None,
        ),
        (
            "a cut's index not looked at",
            "HENCH:follower".to_string(),
            owner,
            5,
            Some(follower),
        ),
    ];
    for (case, tag, given, index, names) in rows {
        assert_eq!(
            resolve_object_tag_at(&world, &tag, given, false, index),
            names,
            "{case}"
        );
    }
}

/// When a tag of ten units or more begins `HENCH`, the conversation shall immediately name the active party member at
/// the place its tenth unit on gives, if any and not the owner. [ResolveObjectTag 0x007F2D80: 0x007F2F1B,
/// 0x007F2F56..0x007F2F66; ForScript_StringToInt, wcstol 0x004C0975]
#[test]
fn a_henchman_tag_names_the_party_member_at_its_place() {
    /// (case, the tag, the owner is the follower, who it names)
    struct Case(&'static str, &'static str, bool, Who);
    const CASES: [Case; 9] = [
        Case(
            "place 1: the follower, not the creature of the tag",
            "HENCHMAN_1",
            false,
            Who::Follower,
        ),
        Case("place 0: the leader", "HENCHMAN_0", false, Who::Leader),
        Case("past the party: none", "HENCHMAN_7", false, Who::Nobody),
        Case("the number read with its base", "HENCHMAN_0x1", false, Who::Follower),
        Case(
            "a leading 0 is octal: 8, past the party",
            "HENCHMAN_010",
            false,
            Who::Nobody,
        ),
        Case(
            "a negative place, compared unsigned: none",
            "HENCHMAN_-1",
            false,
            Who::Nobody,
        ),
        Case(
            "a negative number with a tail: none",
            "HENCHMAN_-12z",
            false,
            Who::Nobody,
        ),
        Case("no number reads 0: the leader", "HENCHMAN_x", false, Who::Leader),
        Case(
            "the member at the place is the owner: none",
            "HENCHMAN_1",
            true,
            Who::Nobody,
        ),
    ];
    for Case(case, tag, owner_is_follower, who) in CASES {
        let (world, owner, follower, decoys) = party_world(&[tag]);
        assert_eq!(members(&world)[1], follower);
        let given = if owner_is_follower { follower } else { owner };
        let expected = match who {
            Who::Follower => Some(follower),
            Who::Leader => Some(leader(world.party_state())),
            Who::Nobody => None,
            Who::Owner | Who::Other | Who::Guard | Who::FarGuard => unreachable!("{case}"),
        };
        assert_eq!(resolve_object_tag(&world, tag, given, false), expected, "{case}");
        assert_ne!(resolve_object_tag(&world, tag, given, false), Some(decoys[0]), "{case}");
    }
}

/// When a tag is under ten units or does not begin with exactly `HENCH`, the conversation shall immediately resolve it as an
/// object's tag, never as a party member's. [ResolveObjectTag 0x007F2D80: 0x007F2DFF, 0x007F2E08, 0x007F2E11;
/// StartsWith 0x004C2E50: 0x004C2EB1, 0x004C2F30, 0x004C2F33..0x004C2F3A]
#[test]
fn a_tag_not_of_the_party_forms_is_an_objects_tag() {
    /// (case, the tag, which an object beside the owner carries)
    struct Case(&'static str, &'static str);
    const CASES: [Case; 11] = [
        Case("the first unit differs", "XENCHMAN_1"),
        Case("the fifth unit differs", "HENCXMAN_1"),
        Case("the fourth unit differs", "HENXHMAN_1"),
        Case("lower case", "henchman_1"),
        Case("title case", "Henchman_1"),
        Case("one unit's case", "HENCh_follower"),
        Case("HENCH after the start", "_HENCHMAN_1"),
        Case("HENCH in the middle", "MAN_HENCH_1"),
        Case("a proper prefix of HENCH", "HENC"),
        Case("one unit", "H"),
        Case("nine units beginning HENCH", "HENCHMAN1"),
    ];
    for Case(case, tag) in CASES {
        let (world, owner, _, decoys) = party_world(&[tag]);
        assert_eq!(resolve_object_tag(&world, tag, owner, false), Some(decoys[0]), "{case}");
    }
}

/// When a cut resolves a `HENCH` tag with no colon and a non-zero place, the conversation shall immediately take that place
/// over the tag's digits; a place of 0 reads the digits. [ResolveObjectTag 0x007F2D80: 0x007F2F11, 0x007F2F15;
/// CutscenePlayer::ResolveTag 0x007CD0A0]
#[test]
fn a_cuts_place_stands_for_the_tags_digits() {
    let (world, owner, follower, decoys) = party_world(&["guard"]);
    // (case, the tag, the owner, the place given, who it names)
    let rows = [
        ("place 1 over the digits 7", "HENCHMAN_7", owner, 1, Some(follower)),
        (
            "place 0 reads the digits 7: past the party",
            "HENCHMAN_7",
            owner,
            0,
            None,
        ),
        ("place 2: past the party", "HENCHMAN_1", owner, 2, None),
        ("the place's member is the owner: none", "HENCHMAN_7", follower, 1, None),
        ("an object's tag ignores the place", "guard", owner, 1, Some(decoys[0])),
    ];
    for (case, tag, given, place, names) in rows {
        assert_eq!(resolve_object_tag_at(&world, tag, given, false, place), names, "{case}");
    }
    assert_eq!(
        resolve_object_tag(&world, "HENCHMAN_7", owner, false),
        None,
        "a line gives place 0"
    );
}

/// When an object's tag is resolved, the conversation shall immediately name its nearest object to the owner, or to the
/// party's leader for an owner that is no creature. [ResolveObjectTag 0x007F2D80: 0x007F2F9C, 0x007F2FC2, 0x007F2FC9,
/// 0x007F2FDA]
#[test]
fn an_objects_tag_names_its_nearest_object_to_the_owner_or_the_leader() {
    let mut world = World::default();
    let module = world.module();
    let here = world.add(ObjectType::Area, "here", "here", module, Vec3::ZERO);
    let there = world.add(ObjectType::Area, "there", "there", module, Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "o", "o", here, Vec3::ZERO);
    world.add(ObjectType::Creature, "guard", "g", here, Vec3::new(9.0, 0.0, 0.0));
    let near = world.add(ObjectType::Creature, "guard", "g", here, Vec3::new(2.0, 0.0, 0.0));
    world.add(ObjectType::Creature, "guard", "g", there, Vec3::new(0.5, 0.0, 0.0));
    let sleeper = world.add(ObjectType::Creature, "sleeper", "s", here, Vec3::new(1.0, 0.0, 0.0));
    world.activity_mut(sleeper).unwrap().active = false;
    let sign = world.add(ObjectType::Placeable, "sign", "sign", here, Vec3::new(9.0, 0.0, 0.0));
    let hero = leader(world.party_state());
    world.put_in_area(hero, here);
    world.place_mut(hero).unwrap().position = Vec3::new(1.5, 0.0, 0.0);
    // (case, the tag, the owner, inactive ones included, who it names)
    let rows = [
        (
            "the nearest in the owner's area, not one nearer elsewhere",
            "guard",
            owner,
            false,
            Some(near),
        ),
        ("compared exactly", "GUARD", owner, false, None),
        (
            "an inactive object passed over without the flag",
            "sleeper",
            owner,
            false,
            None,
        ),
        (
            "an inactive object found with it",
            "sleeper",
            owner,
            true,
            Some(sleeper),
        ),
        (
            "a placeable owner: measured from the leader",
            "guard",
            sign,
            false,
            Some(near),
        ),
    ];
    for (case, tag, given, inactive, names) in rows {
        assert_eq!(resolve_object_tag(&world, tag, given, inactive), names, "{case}");
    }
    world.get_mut(hero).unwrap().kind = ObjectType::Placeable;
    world.remove_part::<crate::game::combat::CreatureData>(hero);
    assert_eq!(
        resolve_object_tag(&world, "guard", sign, false),
        None,
        "neither the owner nor the leader a creature"
    );
}

// ---- The nearest of a tag.

/// When the nearest object of a tag is searched, the conversation shall immediately consider only the reference area's
/// objects, active unless asked, whose tag equals the asked tag filtered. [CCObject::FindNearestByTag 0x006973B0:
/// 0x00697531, 0x00697537, 0x00697556, 0x00697564, 0x00697580; FUN_004c3bc0 0x004C3C96]
#[test]
fn the_nearest_search_considers_the_areas_objects_of_the_filtered_tag() {
    let (mut w, area) = crate::test_support::world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let at = |x: f32| Vec3::new(x, 0.0, 0.0);
    let filtered = w.add(ObjectType::Placeable, "guard_1", "guard", area, at(3.0));
    let long_tag = "a".repeat(63);
    let long = w.add(ObjectType::Placeable, &long_tag, "l", area, at(4.0));
    let guard = w.add(ObjectType::Placeable, "guard", "g", area, at(2.0));
    w.add(ObjectType::Placeable, "door", "door", other, at(1.0));
    let door = w.add(ObjectType::Placeable, "door", "door", area, at(8.0));
    w.add(ObjectType::Placeable, "gate", "gate", other, at(1.0));
    let asleep = w.add(ObjectType::Placeable, "lamp", "l", area, at(1.0));
    w.activity_mut(asleep).unwrap().active = false;
    let awake = w.add(ObjectType::Placeable, "lamp", "l", area, at(5.0));
    w.add(ObjectType::Placeable, "barrel", "b", area, at(1.0));
    let seventy = "a".repeat(70);
    // (case, the tag asked, inactive ones included, what is found)
    let rows = [
        ("the tag asked filtered", "gu-ard_1 !", true, Some(filtered)),
        ("the first 63 units kept", seventy.as_str(), true, Some(long)),
        ("the reference's area alone", "door", true, Some(door)),
        ("one only in another area: none", "gate", true, None),
        ("compared exactly: case", "GUARD", true, None),
        ("compared exactly: a prefix", "guar", true, None),
        ("an exact tag", "guard", true, Some(guard)),
        ("an inactive one passed over", "lamp", false, Some(awake)),
        ("an inactive one included", "lamp", true, Some(asleep)),
        ("no object of the tag: none", "chest", true, None),
    ];
    for (case, tag, inactive, found) in rows {
        assert_eq!(find_nearest_by_tag(&w, me, tag, inactive), found, "{case}");
    }
    w.activity_mut(awake).unwrap().active = false;
    assert_eq!(find_nearest_by_tag(&w, me, "lamp", false), None, "every one inactive");
}

/// If the tag asked is empty or the reference has no area, then the nearest search shall immediately find nothing.
/// [CCObject::FindNearestByTag 0x006973B0: 0x0069742F, 0x0069745E, 0x0069748C; CCObject::Area 0x00695180]
#[test]
fn the_nearest_search_finds_nothing_for_an_empty_tag_or_no_area() {
    let (mut w, area) = crate::test_support::world();
    let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let blank = w.add(ObjectType::Placeable, "", "p", area, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(
        find_nearest_by_tag(&w, me, "", true),
        None,
        "an empty tag, an object of the empty tag beside"
    );
    assert_eq!(
        find_nearest_by_tag(&w, me, "-", true),
        Some(blank),
        "'-' is not empty as asked; filtered it matches the blank tag"
    );
    // An area id naming an object that is no area, and one naming nothing.
    let not_an_area = w.add(ObjectType::Placeable, "x", "x", area, Vec3::ZERO);
    let lost = crate::test_support::creature(&mut w, not_an_area, 0, Vec3::ZERO);
    w.add(
        ObjectType::Placeable,
        "box",
        "box",
        not_an_area,
        Vec3::new(1.0, 0.0, 0.0),
    );
    assert_eq!(
        find_nearest_by_tag(&w, lost, "box", true),
        None,
        "an area id of no area"
    );
    /// Fixture: an id no object has.
    const GONE: u32 = 0x00FF_FF00;
    assert!(w.get(GONE).is_none());
    let astray = crate::test_support::creature(&mut w, GONE, 0, Vec3::ZERO);
    w.add(ObjectType::Placeable, "crate", "crate", GONE, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(
        find_nearest_by_tag(&w, astray, "crate", true),
        None,
        "an area id naming nothing"
    );
}

/// When several objects match, the nearest search shall immediately find the nearest to the reference in 3-D, the
/// reference included, a tie going as the area's lists order them. [CCObject::FindNearestByTag 0x006973B0: 0x006975DE,
/// 0x00697613; FindObjectIndexByX 0x0067CD00, AddToObjectLists 0x006824AB]
#[test]
fn the_nearest_search_finds_the_nearest_in_3d() {
    let (mut w, area) = crate::test_support::world();
    let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let place = |w: &mut World, tag: &str, x: f32, y: f32, z: f32| {
        w.add(ObjectType::Placeable, tag, tag, area, Vec3::new(x, y, z))
    };
    // Nearer in x and y alone, farther with its height.
    place(&mut w, "post", 1.0, 0.0, 4.0);
    let low = place(&mut w, "post", 3.0, 0.0, 0.0);
    place(&mut w, "post", -7.0, 2.0, 0.0);
    // Two at one distance, either side: the greater x, whichever joined first.
    let right = place(&mut w, "urn", 3.0, 0.0, 0.0);
    place(&mut w, "urn", -3.0, 0.0, 0.0);
    place(&mut w, "pot", -3.0, 0.0, 0.0);
    let pot = place(&mut w, "pot", 3.0, 0.0, 0.0);
    // Two at one place: the earlier joiner.
    let first = place(&mut w, "chest", 3.0, 2.0, 0.0);
    place(&mut w, "chest", 3.0, 2.0, 0.0);
    // The reference's own tag: it is at no distance from itself.
    let tagged = w.add(ObjectType::Creature, "post", "c", area, Vec3::new(6.0, 6.0, 0.0));
    // (case, the reference, the tag, what is found)
    let rows = [
        ("the nearest in 3-D", me, "post", low),
        ("one distance: the later by x", me, "urn", right),
        ("one distance, joined the other way: the later by x", me, "pot", pot),
        ("one place: the earlier joiner", me, "chest", first),
        ("the reference itself", tagged, "post", tagged),
    ];
    for (case, reference, tag, found) in rows {
        assert_eq!(find_nearest_by_tag(&w, reference, tag, true), Some(found), "{case}");
    }
}

// ---- A bark's look-at, by who an id names.

/// When a bark ends, the bark manager shall immediately clear the conversation look-at of its owner and its other party,
/// each only where its id names a creature. [EndEntry 0x006FF020: 0x006FF10D, 0x006FF12E; CClientExoApp::GetCreatureById
/// 0x005D58C0: 0x005D58E3, 0x005D58EA, 0x005D58EC..0x005D58FC]
#[test]
fn a_barks_end_clears_the_look_at_of_its_creatures_only() {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let a = world.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
    let b = world.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
    let placeable = world.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
    let trigger = world.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    let item = world.add(ObjectType::Item, "t", "t", area, Vec3::ZERO);
    let never = b + 1000;
    // (case, the owner, the other party, the look-ats cleared)
    let rows = [
        ("two creatures", a, b, vec![(a, None), (b, None)]),
        ("a placeable and an area", placeable, area, vec![]),
        ("a trigger and an area", trigger, area, vec![]),
        ("an item and an area", item, area, vec![]),
        ("no object and an id never given", OBJECT_INVALID, never, vec![]),
        ("no object and a creature", OBJECT_INVALID, a, vec![(a, None)]),
    ];
    for (case, owner, other, cleared) in rows {
        world.clear_look_at_writes();
        end_entry_look_ats(&mut world, owner, other);
        assert_eq!(
            crate::test_support::conversation_written(&world),
            crate::test_support::as_heard(&cleared),
            "{case}"
        );
    }
}
