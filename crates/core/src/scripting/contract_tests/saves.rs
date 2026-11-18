//! The scripting page's requirements of the queue in a save: what `AIMaster::WriteEventQueue` (0x0064A9D0) writes of
//! each queued item and what `AIMaster::Load` (0x0064AAD0) takes back, in which order (the page's property 10).

use super::*;
use crate::scripting::commands::names::{DELAY_EVENT, GET_CURRENT_EVENT, SIGNAL_EVENT};

/// When SignalEvent or DelayEvent queues an event, the AI master shall immediately keep the running script's object as
/// the queued item's caller, which a save writes, the event's own creator as it was. [SignalEvent 0x00657E40: `MOV EDX,
/// [ESI+8]` at 0x00657ED3; DelayEvent 0x00657F30: `MOV ECX, [EBP+8]` at 0x00658064; AddEventDeltaTime 0x0064ACE0, the
/// node's +0xC; `CAIEvent::WriteBaseToSave` 0x0079BE40, field 0x40F9; GetEventCreator 0x006582A0 reads +0x24]
#[test]
fn a_save_writes_the_running_scripts_object_as_the_caller() {
    let mut w = world();
    let a = area(&mut w);
    let [me, to, maker] = ["me", "to", "maker"].map(|tag| object_in(&mut w, a, ObjectType::Creature, tag, ""));
    w.get_mut(me).unwrap().current_event = Some(event(SCRIPTS_OWN, maker, OBJECT_INVALID));
    let current = action(GET_CURRENT_EVENT, 0);
    // SignalEvent(to, GetCurrentEvent(), FALSE), then DelayEvent(60.0, to, GetCurrentEvent(), "").
    let signal = vec![i(0), current.clone(), Op::Const(O(to)), action(SIGNAL_EVENT, 3)];
    let delay = vec![
        s(""),
        current,
        Op::Const(O(to)),
        Op::Const(F(60.0)),
        action(DELAY_EVENT, 4),
        Op::Retn,
    ];
    assert!(run(&mut w, me, [signal, delay].concat()).ok());
    let written: Vec<(u32, u32, u32)> = w
        .write_event_queue()
        .iter()
        .map(|e| (e.caller, e.target, e.data.unwrap().event.creator))
        .collect();
    assert_eq!(written, [(me, to, maker), (me, to, maker)]);
}

/// When a save's engine event 24 is restored beside a script event, the AI master shall immediately hold both in its
/// one queue in that order, the 24 with its floats and objects, for a save to write back. [`CAIEvent::WriteToSave`
/// 0x0079BF10 writes ids 10 and 24 with their data, `WriteToSaveWithData` 0x0079BED0; WriteEventQueue 0x0064A9D0]
#[test]
fn a_restored_engine_event_24_is_written_back_with_its_data() {
    let mut w = world();
    let a = area(&mut w);
    let receiver = object_in(&mut w, a, ObjectType::Creature, "r", "");
    let mover = object_in(&mut w, a, ObjectType::Creature, "m", "");
    let now = w.now;
    w.queue_restored(
        receiver,
        Queued {
            at: now + 5.0,
            event: event(1002, OBJECT_INVALID, receiver),
            script: None,
        },
    );
    w.restore_location_event(receiver, location_event(now + 5.0, Vec3::new(4.0, 5.0, 6.0), mover));
    let written = w.write_event_queue();
    assert_eq!(
        written.iter().map(|e| (e.id, e.target)).collect::<Vec<_>>(),
        [(10, receiver), (24, receiver)]
    );
    let e = &written[1].data.expect("24 is written with its data").event;
    assert_eq!(
        (e.floats.as_slice(), e.objects.as_slice()),
        (&[4.0, 5.0, 6.0][..], &[mover][..])
    );
}

/// When a save is loaded, the AI master shall append each item it keeps in the file's order, not sorted by time, and
/// queue nothing for a plain type ReadFromSave has no case for. [AIMaster::Load 0x0064AAD0: `AIEventList::PushBack` at
/// 0x0064ABD9; `CAIEvent::ReadFromSave` 0x0079C0C0]
#[test]
fn a_load_appends_the_kept_items_in_file_order() {
    /// A plain type ReadFromSave keeps (27, one of its switch's cases), and one it has no case for.
    const KEPT: i32 = 0x1B;
    const UNKEPT: i32 = 17;
    /// A due time later than now, seconds.
    const LATER: f64 = 5.0;
    let mut w = world();
    let c = creature(&mut w, "");
    let now = w.now;
    assert!(w.restore_plain_event(KEPT, c, c, now + LATER));
    assert!(!w.restore_plain_event(UNKEPT, c, c, now));
    assert!(w.restore_plain_event(KEPT, c, c, now));
    let due: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at).collect();
    assert_eq!(due, [now + LATER, now], "appended as read, the unkept one dropped");
}
