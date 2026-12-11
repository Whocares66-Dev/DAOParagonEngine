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
    w.script_state_mut(me)
        .unwrap()
        .replace_current_event(event(SCRIPTS_OWN, maker, OBJECT_INVALID));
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
