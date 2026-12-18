//! The creature's requirements: the GetNearestObject* family (127, 433 to 436, served by
//! `ScriptCommand::GetNearestObjects` 0x00671510 over `GetNearestObjects` 0x006849C0) and UT_GetNearestObjectByTag
//! (360): what each finds and in what order.

use super::*;
use crate::scripting::commands::names::{
    GET_NEAREST_OBJECT, GET_NEAREST_OBJECT_BY_GROUP, GET_NEAREST_OBJECT_BY_HOSTILITY, GET_NEAREST_OBJECT_BY_TAG,
    UT_GET_NEAREST_OBJECT_BY_TAG,
};

/// script.ldf's OBJECT_TYPE_ALL and OBJECT_TYPE_CREATURE.
const ALL: i32 = -1;
const CREATURE: i32 = 32;
/// The y of the creatures a filter test asks about: far from the hero, who stands at the origin.
const ROW_Y: f32 = 100.0;

/// The objects of the answer's array.
fn found(answer: Vec<Value>) -> Vec<Value> {
    match answer.as_slice() {
        [Value::Array(crate::scripting::value::OBJECTS, items)] => items.to_vec(),
        other => panic!("{other:?}"),
    }
}

/// The objects a filter case may find.
#[derive(Clone, Copy)]
enum Who {
    Friend,
    Foe,
    FarFoe,
    Item,
    Bookcase,
}

/// A filter case: the command asked of the source and what it finds, nearest first.
struct Case {
    name: &'static str,
    ask: fn(&mut World, u32) -> Vec<Value>,
    finds: &'static [Who],
}

fn ask_case(name: &'static str, ask: fn(&mut World, u32) -> Vec<Value>, finds: &'static [Who]) -> Case {
    Case { name, ask, finds }
}

/// GetNearestObjectByHostility(me, hostile, CREATURE, count, perceived).
fn by_hostility(w: &mut World, me: u32, hostile: i32, count: i32, perceived: i32) -> Vec<Value> {
    let args = [O(me), I(hostile), I(CREATURE), I(count), I(0), I(perceived), I(0)];
    call(w, me, GET_NEAREST_OBJECT_BY_HOSTILITY, &args)
}

/// GetNearestObject(me, ALL, count, living).
fn nearest(w: &mut World, me: u32, count: i32, living: i32) -> Vec<Value> {
    call(
        w,
        me,
        GET_NEAREST_OBJECT,
        &[O(me), I(ALL), I(count), I(living), I(0), I(0)],
    )
}

/// GetNearestObjectByTag(me, tag, kind, count).
fn by_tag(w: &mut World, me: u32, tag: &str, kind: i32, count: i32) -> Vec<Value> {
    let args = [O(me), Value::String(tag.into()), I(kind), I(count), I(0), I(0), I(0)];
    call(w, me, GET_NEAREST_OBJECT_BY_TAG, &args)
}

/// When a script asks a GetNearestObject* of a source, the creature shall immediately answer the objects its filters
/// pass, nearest first, each filter as its row states it. [ScriptCommand::GetNearestObjects
/// 0x00671510: the group -1 and hostility 0 at 0x0067156E, 0x00671572; the filters 0x0067FEC0]
#[test]
fn get_nearest_objects_answers_what_its_filters_pass() {
    let cases = [
        ask_case(
            "ByHostility on, perceived: the perceived foe",
            |w, me| by_hostility(w, me, 1, 5, 1),
            &[Who::FarFoe],
        ),
        ask_case(
            "ByHostility on: both foes",
            |w, me| by_hostility(w, me, 1, 5, 0),
            &[Who::Foe, Who::FarFoe],
        ),
        ask_case(
            "ByHostility off: everything, the friend too",
            |w, me| by_hostility(w, me, 0, 3, 0),
            &[Who::Friend, Who::Foe, Who::FarFoe],
        ),
        ask_case("a count of 0 is 1", |w, me| by_hostility(w, me, 1, 0, 0), &[Who::Foe]),
        ask_case(
            "GetNearestObject: active objects alone, the inactive bookcase passed over",
            |w, me| nearest(w, me, 4, 0),
            &[Who::Item, Who::Friend, Who::Foe, Who::FarFoe],
        ),
        ask_case(
            "living: an item is never living",
            |w, me| nearest(w, me, 1, 1),
            &[Who::Friend],
        ),
        ask_case(
            "ByTag: \"wolf\" is \"Wolf\", creatures alone",
            |w, me| by_tag(w, me, "wolf", CREATURE, 5),
            &[Who::Friend, Who::Foe, Who::FarFoe],
        ),
        ask_case(
            "ByTag finds the inactive bookcase",
            |w, me| by_tag(w, me, "bookcase_2", ALL, 1),
            &[Who::Bookcase],
        ),
        ask_case(
            "ByGroup -1 is any group",
            |w, me| {
                let args = [O(me), I(-1), I(CREATURE), I(3), I(0), I(0), I(0)];
                call(w, me, GET_NEAREST_OBJECT_BY_GROUP, &args)
            },
            &[Who::Friend, Who::Foe, Who::FarFoe],
        ),
    ];
    let (mut w, area) = world();
    let at = |x| Vec3::new(x, ROW_Y, 0.0);
    let me = tagged(&mut w, area, "me", 0, at(0.0));
    let item = object(&mut w, area, ObjectType::Item, "wolf", at(0.5));
    let friend = tagged(&mut w, area, "Wolf", 0, at(1.0));
    let bookcase = object(&mut w, area, ObjectType::Placeable, "bookcase_2", at(3.0));
    w.activity_mut(bookcase).unwrap().active = false;
    let foe = tagged(&mut w, area, "wolf", 4, at(5.0));
    let far_foe = tagged(&mut w, area, "wolf", 4, at(9.0));
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(4), I(1)]);
    perception_range(&mut w, me, 10.0);
    let sight = Sight {
        blind: vec![(me, foe)],
        ..Sight::default()
    };
    frames(&mut w, &sight, &[16.0]);
    let id = |who| match who {
        Who::Friend => friend,
        Who::Foe => foe,
        Who::FarFoe => far_foe,
        Who::Item => item,
        Who::Bookcase => bookcase,
    };
    for c in cases {
        let finds: Vec<Value> = c.finds.iter().map(|&who| O(id(who))).collect();
        assert_eq!(found((c.ask)(&mut w, me)), finds, "{}", c.name);
    }
}

/// When a script asks GetNearestObject of a source, the creature shall immediately answer the first `count` found,
/// those at one distance in the order the walk outward over the area's x-sorted list meets them. [GetNearestObjects
/// 0x006849C0: the walk 0x00684D71-0x00684DA3, the tie 0x00684D2F; FindObjectIndexByX 0x0067CD00 at 0x0067CD83; the
/// caller's cut 0x00671828]
#[test]
fn get_nearest_object_orders_ties_by_the_walk() {
    struct Case {
        name: &'static str,
        xs: &'static [f32],
        source: usize,
        count: i32,
        finds: &'static [usize],
    }
    let case = |name, xs, source, count, finds| Case {
        name,
        xs,
        source,
        count,
        finds,
    };
    let cases = [
        // GetNearestObjects visits offsets +1, -1, -2, +2. With the source at x=0, the inactive hero
        // occupies +1 so the lower match wins. Away from the hero the upper match is at +1.
        case(
            "one each side, no intervening object",
            &[-6.0, -5.0, -4.0],
            1,
            5,
            &[2, 0],
        ),
        case(
            "the inactive hero between source and upper",
            &[-1.0, 0.0, 1.0],
            1,
            5,
            &[0, 2],
        ),
        case("the first count kept", &[-1.0, 0.0, 1.0], 1, 1, &[0]),
        case(
            "-2 before +2, whatever the ids",
            &[2.0, -1.0, -2.0, 0.0],
            3,
            5,
            &[1, 2, 0],
        ),
    ];
    for c in cases {
        let (mut w, area) = world();
        let hero = w.hero();
        let ids: Vec<u32> =
            c.xs.iter()
                .map(|&x| creature(&mut w, area, 0, Vec3::new(x, 0.0, 0.0)))
                .collect();
        let args = [O(ids[c.source]), I(ALL), I(c.count), I(0), I(0), I(0)];
        let finds: Vec<Value> = c.finds.iter().map(|&i| O(ids[i])).collect();
        assert_eq!(
            found(call(&mut w, hero, GET_NEAREST_OBJECT, &args)),
            finds,
            "{}",
            c.name
        );
    }
}

/// When a script asks UT_GetNearestObjectByTag of two objects of the tag at one distance, the creature shall
/// immediately answer the one the x-sorted walk meets first, the greater x, not the lower id. [UT_GetNearestObjectByTag
/// 0x0066DB20: GetNearestObjects called at 0x0066DC0A]
#[test]
fn ut_get_nearest_object_by_tag_breaks_a_tie_by_the_walk() {
    let (mut w, area) = world();
    let hero = w.hero();
    object(&mut w, area, ObjectType::Placeable, "t", Vec3::new(-3.0, 0.0, 0.0));
    let upper = object(&mut w, area, ObjectType::Placeable, "t", Vec3::new(3.0, 0.0, 0.0));
    let args = [O(hero), Value::String("t".into()), I(0)];
    assert_eq!(call(&mut w, hero, UT_GET_NEAREST_OBJECT_BY_TAG, &args), [O(upper)]);
}

#[test]
fn a_tag_search_checks_live_area_members_before_deciding_a_match_is_unique() {
    let (mut w, area) = world();
    let hero = w.hero();
    let prefix = "x".repeat(64);
    let tag = format!("{prefix}_north");
    let args = [O(hero), Value::String(tag.clone().into()), I(0)];
    let far = object(&mut w, area, ObjectType::Placeable, &tag, Vec3::X * 8.0);
    let near = object(&mut w, area, ObjectType::Creature, &tag.to_ascii_uppercase(), Vec3::X);
    w.activity_mut(near).unwrap().active = false;
    assert_eq!(call(&mut w, hero, UT_GET_NEAREST_OBJECT_BY_TAG, &args), [O(near)]);
    w.retag(near, &format!("{prefix}_south").to_ascii_uppercase());
    assert_eq!(call(&mut w, hero, UT_GET_NEAREST_OBJECT_BY_TAG, &args), [O(far)]);
    let waiting = w.add_waiting(None, ObjectType::Creature, "wait", "", area, Vec3::X);
    let args = [O(waiting), Value::String(tag.into()), I(0)];
    assert_eq!(
        call(&mut w, hero, UT_GET_NEAREST_OBJECT_BY_TAG, &args),
        [O(crate::scripting::value::OBJECT_INVALID)]
    );
}
