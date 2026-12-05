//! The scripting page's requirements of the receiver's switch for the queued items that are no script event: a save's
//! plain events handed to their owners by `CCCreature::EventHandler` (0x006A25C0), `CCItem::EventHandler` (0x00753B10)
//! and `CCObject::EventHandler` (0x00698A50), none of them running a script.

use super::*;
use crate::game::items::{ItemData, ItemTemplate};

/// The type of a save's destroy (11), item use (16) and net event (27) as `CAIEvent::ReadFromSave` (0x0079C0C0) keeps them.
const DESTROY: i32 = 0xB;
const ITEM_USE: i32 = 0x10;
const NET: i32 = 0x1B;

/// When a save's engine event 24 falls due, the receiver shall place the creature its object 0 names at its floats 0 to
/// 2 in the receiver's area, the facing kept, running no script. [CCCreature::EventHandler 0x006A25C0: taken at
/// 0x006A2633, 0x006A267F, 0x006A2683, the call at 0x006A26AF, freed at 0x006A26B3]
#[test]
fn an_engine_event_24_places_the_named_creature() {
    let mut w = world();
    let a = area(&mut w);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let receiver = object_in(&mut w, a, ObjectType::Creature, "r", "rec");
    let mover = object_in(&mut w, elsewhere, ObjectType::Creature, "m", "rec");
    // Restored from the save with its first entry made, so the move to another area queues no SPAWN (0x006B6C0D).
    w.mark_spawned(mover);
    w.place_mut(mover).unwrap().set_facing(90.0);
    let mut book = reporters(&["rec"]);
    let now = w.world_ms();
    w.restore_location_event(receiver, location_event(now + 1000, Vec3::new(1.0, 2.0, 3.0), mover));
    assert!(drain(&mut w, &mut book).ran.is_empty());
    assert_eq!(w.place(mover).unwrap().area, elsewhere, "not due yet");
    later(&mut w, 1000);
    assert!(drain(&mut w, &mut book).ran.is_empty(), "no script runs");
    let m = w.place(mover).unwrap();
    assert_eq!((m.area, m.position), (a, Vec3::new(1.0, 2.0, 3.0)));
    assert!((m.facing() - 90.0).abs() < 1e-3, "the facing kept");
    // A mover that is not a creature, or a receiver that is not one, places nothing.
    let placeable = object_in(&mut w, elsewhere, ObjectType::Placeable, "p", "");
    let now = w.world_ms();
    w.restore_location_event(receiver, location_event(now, Vec3::new(5.0, 5.0, 5.0), placeable));
    w.restore_location_event(placeable, location_event(now, Vec3::new(5.0, 5.0, 5.0), mover));
    assert!(drain(&mut w, &mut book).ran.is_empty());
    assert_eq!(w.place(placeable).unwrap().area, elsewhere);
    assert_eq!(w.place(mover).unwrap().position, Vec3::new(1.0, 2.0, 3.0));
    assert!(queued(&w).is_empty(), "every one spent");
}

/// If the engine event 24's receiver is in no area, then the receiver shall place nothing, the event spent with no script
/// run. [CCCreature::EventHandler 0x006A25C0: `CCObject::Area` 0x00695180 answering 0, the `JZ` at 0x006A2683, 0x006A26B1]
#[test]
fn an_engine_event_24_to_a_receiver_in_no_area_places_nothing() {
    let mut w = world();
    let a = area(&mut w);
    let receiver = object_in(&mut w, a, ObjectType::Creature, "r", "rec");
    let mover = object_in(&mut w, a, ObjectType::Creature, "m", "");
    w.put_in_area(receiver, OBJECT_INVALID);
    let before = w.place(mover).unwrap().position;
    let now = w.world_ms();
    w.restore_location_event(receiver, location_event(now, Vec3::new(7.0, 8.0, 9.0), mover));
    assert!(drain(&mut w, &mut reporters(&["rec"])).ran.is_empty(), "no script runs");
    let m = w.place(mover).unwrap();
    assert_eq!((m.area, m.position), (a, before));
    assert!(queued(&w).is_empty(), "the event is spent");
}

/// When a save's destroy, item use or net event falls due, the receiver shall run no script and change the object as
/// its owner does (a destroy sparing CharType 1, an item use taking one of a stack). [CCCreature::EventHandler
/// 0x006A25C0: `CMP byte [EBX+0x7D4], 1` at 0x006A2606, `JZ` at 0x006A260D, the base handler at 0x006A2622, 27 to the
/// net layer at 0x006A25D6, 16 passed on at 0x006A2633; CCItem::EventHandler 0x00753B10, slots 0x1CC and 0x198;
/// CCObject::EventHandler 0x00698A50, no case for 16 on a creature past 0x00698BA4]
#[test]
fn a_saves_plain_event_changes_its_object_as_its_owner_does() {
    #[derive(Clone, Copy, Debug)]
    enum Then {
        /// The object is there with its area and place.
        Kept,
        Destroyed,
        /// An item's stack, after the first use and after the second.
        Stack(i32, i32),
    }
    struct Row {
        case: &'static str,
        kind: i32,
        /// The creature's CharType, or none for an item of a stack of 2.
        char_type: Option<Option<i32>>,
        then: Then,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a destroy of CharType 1: dropped", kind: DESTROY, char_type: Some(Some(1)), then: Then::Kept },
        Row { case: "a destroy of CharType 2: carried out", kind: DESTROY, char_type: Some(Some(2)), then: Then::Destroyed },
        Row { case: "a destroy of no CharType: carried out", kind: DESTROY, char_type: Some(None), then: Then::Destroyed },
        Row { case: "a net event: nothing", kind: NET, char_type: Some(None), then: Then::Kept },
        Row { case: "an item use on a creature: nothing", kind: ITEM_USE, char_type: Some(None), then: Then::Kept },
        Row { case: "an item use on an item: one of its stack, the last destroying it", kind: ITEM_USE, char_type: None, then: Then::Stack(1, 0) },
    ];
    for Row {
        case,
        kind,
        char_type,
        then,
    } in rows
    {
        let mut w = world();
        let a = area(&mut w);
        let c = object_in(&mut w, a, ObjectType::Creature, "c", "rec");
        let o = match char_type {
            Some(t) => {
                if let Some(t) = t {
                    crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
                        .profile
                        .char_type = t;
                }
                c
            }
            None => {
                let item = w.add(ObjectType::Item, "potion", "potion", OBJECT_INVALID, Vec3::ZERO);
                let mut data = ItemData::of(&ItemTemplate {
                    stack: 2,
                    ..Default::default()
                });
                data.owner = c;
                w.get_mut(item).unwrap().item = Some(data);
                item
            }
        };
        let mut book = reporters(&["rec"]);
        let before = w.place(o).map(|x| (x.area, x.position));
        let now = w.world_ms();
        assert!(w.restore_plain_event(kind, o, o, now + 1000), "{case}");
        if matches!(then, Then::Stack(..)) {
            assert!(w.restore_plain_event(kind, o, o, now + 2000), "{case}");
        }
        assert!(drain(&mut w, &mut book).ran.is_empty(), "{case}: not due yet");
        later(&mut w, 1000);
        assert!(drain(&mut w, &mut book).ran.is_empty(), "{case}: no script runs");
        match then {
            Then::Kept => assert_eq!(w.place(o).map(|x| (x.area, x.position)), before, "{case}"),
            Then::Destroyed => assert!(w.get(o).is_none(), "{case}"),
            Then::Stack(first, second) => {
                assert_eq!(
                    w.get(o).and_then(|x| x.item.as_ref()).map(|i| i.stack),
                    Some(first),
                    "{case}"
                );
                later(&mut w, 1000);
                drain(&mut w, &mut book);
                assert_eq!(
                    w.get(o).and_then(|x| x.item.as_ref()).map(|i| i.stack),
                    (second > 0).then_some(second),
                    "{case}"
                );
                assert!(w.get(c).is_some(), "{case}: the creature untouched");
            }
        }
    }
}
