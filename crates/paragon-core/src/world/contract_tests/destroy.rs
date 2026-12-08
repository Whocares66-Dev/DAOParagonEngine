//! An object's destruction by a script: the request, its event on the AI master's queue, and what decides it when the
//! event comes.

use super::*;

/// A destroy's delay in milliseconds, and the same in seconds of the host's clock.
const DELAY_MS: i32 = 1_000;
const DELAY_S: f64 = 1.0;

/// When a script asks DestroyObject, the object shall exist and answer IsObjectValid until its destroy event is
/// delivered, a second ask meanwhile queuing nothing, so the first delay stands. [`CCObject::ForScript_DestroyObject`
/// 0x00696A60 (+0x2BD tested and set), `AddEventDeltaTime(0, ms, self, self, 0xB)` 0x0064ACE0; `CCObject::EventHandler`
/// 0x00698A50]
#[test]
fn destroy_object_leaves_the_object_until_its_event() {
    let (mut w, area) = world();
    due(&mut w);
    let p = object(&mut w, area, ObjectType::Placeable, "p", Vec3::ZERO);
    destroy_object(&mut w, p, DELAY_MS);
    assert!(is_valid(&mut w, p), "not inside the call");
    destroy_object(&mut w, p, 0);
    due(&mut w);
    assert!(is_valid(&mut w, p), "the second ask, with no delay, queued nothing");
    frame(&mut w, DELAY_S);
    due(&mut w);
    assert!(!is_valid(&mut w, p), "destroyed when its event came");
    assert!(!exists(&w, p));
}

#[derive(Debug)]
struct Decided {
    name: &'static str,
    destroyable_when_asked: bool,
    destroyable_at_delivery: bool,
    destroyed: bool,
}

/// When an object's destroy event is delivered, the object shall be destroyed if it is destroyable then, whatever it
/// was when asked, and else kept with its request standing. [`CCObject::EventHandler` 0x00698A50: 0xB at 0x00698B41,
/// +0x2BC at 0x00698B46, `JZ` at 0x00698B4D, slot +0xFC at 0x00698B5B, slot 0 at 0x00698B65]
#[test]
fn a_destroy_is_decided_by_destroyable_at_delivery() {
    #[rustfmt::skip]
    let rows = [
        Decided { name: "destroyable throughout", destroyable_when_asked: true, destroyable_at_delivery: true, destroyed: true },
        Decided { name: "destroyable when asked, not when it comes", destroyable_when_asked: true, destroyable_at_delivery: false, destroyed: false },
        Decided { name: "not destroyable when asked, destroyable when it comes", destroyable_when_asked: false, destroyable_at_delivery: true, destroyed: true },
        Decided { name: "not destroyable throughout", destroyable_when_asked: false, destroyable_at_delivery: false, destroyed: false },
    ];
    for row in rows {
        let (mut w, area) = world();
        due(&mut w);
        let p = object(&mut w, area, ObjectType::Placeable, "p", Vec3::ZERO);
        set_destroyable(&mut w, p, row.destroyable_when_asked);
        destroy_object(&mut w, p, DELAY_MS);
        set_destroyable(&mut w, p, row.destroyable_at_delivery);
        frame(&mut w, DELAY_S);
        assert!(due(&mut w).is_empty(), "{}: the destroy runs no script", row.name);
        assert_eq!(!is_valid(&mut w, p), row.destroyed, "{}", row.name);
        assert_eq!(queued(&w), 0, "{}: the event spent", row.name);
    }
}

/// If a destroy was refused at its delivery, then a later DestroyObject on that object shall never queue a destroy,
/// though it is made destroyable since. [`CCObject::ForScript_DestroyObject` 0x00696A60 tests +0x2BD, which 0x00698A50
/// leaves set]
#[test]
fn a_refused_destroy_is_final() {
    let (mut w, area) = world();
    due(&mut w);
    let p = object(&mut w, area, ObjectType::Placeable, "p", Vec3::ZERO);
    set_destroyable(&mut w, p, false);
    destroy_object(&mut w, p, 0);
    due(&mut w);
    assert!(is_valid(&mut w, p), "refused at delivery");
    set_destroyable(&mut w, p, true);
    destroy_object(&mut w, p, 0);
    assert_eq!(queued(&w), 0, "the request stands from the refused destroy: no event");
    due(&mut w);
    assert!(is_valid(&mut w, p));
}

/// When the hero's destroy event is delivered, the creature shall never be destroyed. [`CCCreature::EventHandler`
/// 0x006A25C0 returns at event 0xB for character type 1 before the base handler]
#[test]
fn destroy_object_never_destroys_the_hero() {
    let (mut w, _) = world();
    due(&mut w);
    let hero = w.hero();
    destroy_object(&mut w, hero, 0);
    due(&mut w);
    assert!(is_valid(&mut w, hero));
}

/// When a script asks SetDestroyable(o, value), the object shall immediately store whether the value is non-zero, so
/// IsDestroyable answers 1 for any non-zero and 0 for 0. [`SETDESTROYABLE` 0x00659AB0: +0x2BC = value != 0;
/// `ISDESTROYABLE` 0x00659A50]
#[test]
fn set_destroyable_stores_whether_the_value_is_non_zero() {
    let (mut w, area) = world();
    let p = object(&mut w, area, ObjectType::Placeable, "p", Vec3::ZERO);
    assert_eq!(is_destroyable(&mut w, p), Value::Int(1), "a placeable as made");
    for (value, answer) in [(7, 1), (0, 0), (-1, 1), (1, 1)] {
        set_destroyable_to(&mut w, p, value);
        assert_eq!(is_destroyable(&mut w, p), Value::Int(answer), "{value}");
    }
}

/// If DestroyObject, SetDestroyable or IsDestroyable is asked of an area, the module or the party, then the object
/// shall immediately answer 0 and destroy, set and request nothing. [`CClientExoApp::GetObjectById` 0x005D5BE0's cast
/// in `SETDESTROYABLE` 0x00659AB0, `ISDESTROYABLE` 0x00659A50 and `CCObject::ForScript_DestroyObject` 0x00696A60's
/// caller]
#[test]
fn an_area_the_module_and_the_party_are_never_destroyed() {
    let (mut w, area) = world();
    let (module, party) = (w.module(), w.party());
    due(&mut w);
    for o in [area, module, party] {
        set_destroyable_to(&mut w, o, 1);
        assert_eq!(is_destroyable(&mut w, o), Value::Int(0), "{o:#x}");
        destroy_object(&mut w, o, 0);
        due(&mut w);
        assert!(exists(&w, o) && !destroy_pending(&w, o), "{o:#x}");
    }
}

/// When objects are destroyed by their events, the object shall tell the host each one in the order destroyed.
/// [`CCObject::EventHandler` 0x00698A50 at event 0xB; `~CCObject` 0x0069A140]
#[test]
fn the_host_is_told_each_destroyed_object_in_order() {
    let (mut w, area) = world();
    let a = object(&mut w, area, ObjectType::Placeable, "a", Vec3::ZERO);
    let b = object(&mut w, area, ObjectType::Placeable, "b", Vec3::ZERO);
    due(&mut w);
    destroyed_told(&mut w);
    destroy_object(&mut w, b, DELAY_MS);
    destroy_object(&mut w, a, 0);
    due(&mut w);
    assert_eq!(destroyed_told(&mut w), [a]);
    frame(&mut w, DELAY_S);
    due(&mut w);
    assert_eq!(destroyed_told(&mut w), [b]);
}

/// When an object's destroy event is delivered, the object table, the module's tag index, its area's x list and the AI
/// master's update list shall have let it go before the delivery returns. [`CCObject::EventHandler` 0x00698A50 at event
/// 0xB (the destructor, slot 0, at 0x00698B65); `~CCObject` 0x0069A140: the tag index (0x00600270), `RemoveFromArea`,
/// `CGameObjectArray::RemoveObject` at 0x0069A3C7; `~CCPlaceable` 0x00751160's `AIMaster::ClearAILevel` 0x0064B240]
#[test]
fn a_destroyed_object_is_gone_from_every_list_when_its_event_returns() {
    let (mut w, area) = world();
    due(&mut w);
    let p = object(&mut w, area, ObjectType::Placeable, "doomed", Vec3::ZERO);
    let held = |w: &World| {
        [
            exists(w, p),
            w.by_tag("doomed", 0) == Some(p),
            by_x(w, area, &[p]) == [p],
            w.slice()
                .list(crate::world::objects::placeables::INITIAL_AI_LEVEL as usize)
                .contains(&p),
        ]
    };
    assert_eq!(held(&w), [true; 4], "listed everywhere once made");
    destroy_object(&mut w, p, 0);
    due(&mut w);
    assert_eq!(held(&w), [false; 4]);
}

/// When an object is destroyed, the object shall immediately be gone from the object table, every object attached to it
/// lose its owner, one attached to another keep its, and it leave its owner's list. [`~CCObject` 0x0069A140:
/// `CGameObjectArray::RemoveObject` at 0x0069A3C7, the owner links 0x0069A330-0x0069A36B, `VectorRemoveValue` at
/// 0x0069A31E]
#[test]
fn a_destroyed_object_leaves_the_table_and_its_attachments() {
    let (mut w, area) = world();
    let owner = creature(&mut w, area, "owner", Vec3::ZERO);
    let other = creature(&mut w, area, "other", Vec3::ZERO);
    let mine = [attached_aoe(&mut w, area, owner), attached_aoe(&mut w, area, owner)];
    let theirs = attached_aoe(&mut w, area, other);
    destroyed(&mut w, owner);
    assert!(!exists(&w, owner) && exists(&w, other));
    assert_eq!(
        mine.map(|a| owner_of(&w, a)),
        [crate::scripting::value::OBJECT_INVALID; 2]
    );
    assert_eq!(owner_of(&w, theirs), other);
    let kept = attached_aoe(&mut w, area, other);
    destroyed(&mut w, theirs);
    assert!(exists(&w, other));
    assert_eq!(owner_of(&w, kept), other, "the owner's other attachment stands");
}

/// When an object is destroyed, the client master shall immediately take it off its shown list, the others kept in
/// order. [`~CCObject` 0x0069A140: `ClientAIMaster::UnregisterObject` 0x00649C30 at 0x0069A39C]
#[test]
fn a_destroyed_object_leaves_the_shown_list() {
    let (mut w, ids) = shown_placeables(3);
    destroyed(&mut w, ids[1]);
    assert_eq!(shown_list(&w, &ids), [ids[0], ids[2]]);
}

/// When an object is destroyed, the object shall immediately ask the host to stop its visual effects gracefully.
/// [`~CCObject` 0x0069A140 at 0x0069A440, 0x0079EC20]
#[test]
fn a_destroyed_object_asks_its_visual_effects_stopped_gracefully() {
    let (mut w, area) = world();
    let p = object(&mut w, area, ObjectType::Placeable, "p", Vec3::ZERO);
    visuals_stopped(&mut w);
    destroyed(&mut w, p);
    assert_eq!(visuals_stopped(&mut w), [(p, true)]);
}
