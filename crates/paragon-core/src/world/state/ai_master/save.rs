//! Save and load of the AI master's event queue.

use super::{LOCATION_EVENT, SAVED_DATA_EVENTS, SAVED_PLAIN_EVENTS, SCRIPT_EVENT};
use crate::scripting::events::{EventData, Queued};
use crate::world::World;
use crate::world::state::timer::DAY_MS;

/// One queued event as `AIMaster::WriteEventQueue` (0x0064A9D0) writes it, by `CAIEvent::WriteToSave` (0x0079BF10).
#[derive(Clone, Copy, Debug)]
pub struct WrittenEvent<'a> {
    /// Its template (`CAIEvent::GetSaveStructType` 0x0079BDF0): the script one (ESCR) for id 10 alone, the base one
    /// (EBAS) for every other.
    pub script_template: bool,
    /// Its due day and milliseconds of the world timer (the node's +4 and +8, `WriteBaseToSave` 0x0079BE40), as they
    /// are, one already due included.
    pub day: i32,
    pub time: i32,
    /// Its caller (+0xC) and the object it is delivered to (+0x10).
    pub caller: u32,
    pub target: u32,
    /// The engine's id (+0x14): 10 for a script's event, else the plain event's own.
    pub id: i32,
    /// The event with its data, for the ids written with it (`WriteToSaveWithData` 0x0079BED0: 10 and 24); none for the
    /// rest, which write the five base fields alone.
    pub data: Option<&'a Queued>,
}

/// One record of a save's AI event list (the list field 0x40F6 that `AIMaster::Load` 0x0064AAD0 reads), as
/// `CAIEvent::ReadFromSave` (0x0079C0C0) reads it: the five base fields (`ReadBaseFromSave` 0x0079BF60, fields 0x40F7
/// to 0x40FB) and, where the record has one, its script event (field 0x410A, `ReadFromSaveWithData` 0x0079C000).
#[derive(Clone, Debug)]
pub struct ReadEvent {
    /// Its due day and milliseconds of the world timer, as written (0x40F7, 0x40F8).
    pub day: i32,
    pub time: i32,
    /// Its caller (0x40F9) and the object it is delivered to (0x40FA).
    pub caller: u32,
    pub target: u32,
    /// The engine's id (0x40FB), which alone decides how the record is read.
    pub id: i32,
    /// The script event's struct (0x410A), where the record has one.
    pub data: Option<ReadScriptEvent>,
}

/// A record's script event (`CScriptEvent::ReadFromSave` 0x0069CDC0): the event with its data, and its script where it
/// names one.
#[derive(Clone, Debug)]
pub struct ReadScriptEvent {
    pub event: EventData,
    pub script: Option<String>,
}

impl World {
    /// `AIMaster::WriteEventQueue` (0x0064A9D0): every queued event, whatever its id, one record each in the list's
    /// order from the front (`GetFrontNode` 0x00A3BB80, `StepForward` 0x00A3BB90), each as `CAIEvent::WriteToSave`
    /// (0x0079BF10) writes it: its template by its id ([`WrittenEvent::script_template`]), its due time as it stands,
    /// past or not, its caller, the object it goes to and its id, and its data for ids 10 and 24.
    ///
    /// The caller (the node's +0xC, field 0x40F9, `WriteBaseToSave` 0x0079BE40) is the object the event was queued by,
    /// kept apart from the data's creator: what a save gave it ([`World::load`]), the running script's object for
    /// `SignalEvent` and `DelayEvent` ([`World::add_event_delta_time_by`]), and the event's creator for the entry
    /// points that name no other ([`World::queue_to`]).
    ///
    /// The due time is the node's own pair (+4, +8): for an event kept with milliseconds outside a day
    /// ([`Self::insert_later`]) that pair's day and the milliseconds that make its count up, negative or a day's and
    /// more as the exe holds them.
    pub fn write_event_queue(&self) -> Vec<WrittenEvent<'_>> {
        self.event_queue()
            .0
            .iter()
            .map(|(to, q, caller, off)| {
                let id = q.event.plain.unwrap_or(SCRIPT_EVENT);
                let (day, time) = match off {
                    Some(day) => (*day, (q.at - i64::from(*day) * DAY_MS) as i32),
                    None => (q.at.div_euclid(DAY_MS) as i32, q.at.rem_euclid(DAY_MS) as i32),
                };
                WrittenEvent {
                    script_template: id == SCRIPT_EVENT, // 0x0079BDF0
                    day,
                    time,
                    caller: *caller,
                    target: *to,
                    id,
                    data: SAVED_DATA_EVENTS.contains(&id).then_some(q), // 0x0079BF10
                }
            })
            .collect()
    }

    /// `AIMaster::Load` (0x0064AAD0): a save's AI event list (field 0x40F6) read back element by element in file order,
    /// each record that `CAIEvent::ReadFromSave` (0x0079C0C0) keeps appended to the queue (`AIEventList::PushBack`, the
    /// call at 0x0064ABD9) with no time comparison, and each it does not deleted (slot 0 at 0x0064ABCD). Answers how
    /// many were kept.
    ///
    /// The record's id alone decides (the switch at 0x0079C0F0): one of [`SAVED_PLAIN_EVENTS`] is read as its five base
    /// fields, whatever else the record holds ([`World::restore_plain_event`]); one of [`SAVED_DATA_EVENTS`] with its
    /// script event too, which is always kept (`ReadBaseFromSave` 0x0079BF60 and `CScriptEvent::ReadFromSave`
    /// 0x0069CDC0 both answer true), a record without that struct reading the constructor's event
    /// (`CScriptEvent::CScriptEvent` 0x0069BAC0: type 0, no creator or target, no script); any other id is deleted. The
    /// due time is the record's day and milliseconds as written (`ReadBaseFromSave` reads them raw), one already past
    /// included, so it keeps its own moment and the next save writes it again ([`World::write_event_queue`]); the world
    /// timer is the save's already ([`World::set_clocks`]).
    ///
    /// An event that names no target of its own is kept so: `CScriptEvent::ReadFromSave` reads the event's own fields
    /// and the record's target is the queue entry's alone. It takes the object it is delivered to only when it runs,
    /// and only on a `CCObject` (`CCObject::DeliverEventScript` 0x006985F0; [`crate::scripting::events`]' delivery): an
    /// area's or the module's script still reads OBJECT_INVALID from it, and the next save writes it back as it was
    /// read.
    ///
    /// The caller of a record (field 0x40F9, the node's +0xC, which `ReadBaseFromSave` reads for ids 10 and 0x18 as for
    /// the rest) is kept with its entry, apart from the event's creator, and the next save writes it back
    /// ([`World::write_event_queue`]).
    ///
    /// The list reader's null checks (0x0064AB5E, 0x0064AB84) and the failed allocation (0x0064AB9A) have no case here:
    /// the records come parsed. The exe answers a constant 1 (`MOV EAX, 0x1` at 0x0064ABEB), whatever it kept; this
    /// answers the count kept, for the load's log.
    pub fn load(&mut self, records: impl IntoIterator<Item = ReadEvent>) -> usize {
        let mut kept = 0;
        for record in records {
            let at = i64::from(record.day) * DAY_MS + i64::from(record.time);
            // The pair is read as the file has it (`ReadBaseFromSave` 0x0079BF60): milliseconds outside a day stay so,
            // and the compare answers -2 for them (0x00A35BE0).
            let off = (!(0..DAY_MS).contains(&i64::from(record.time))).then_some(record.day);
            if SAVED_PLAIN_EVENTS.contains(&record.id) {
                if self.restore_plain_event(record.id, record.caller, record.target, at) {
                    kept += 1;
                    if let Some(last) = self.event_queue_mut().0.last_mut() {
                        last.3 = off;
                    }
                }
                continue;
            }
            if !SAVED_DATA_EVENTS.contains(&record.id) {
                continue; // CAIEvent::ReadFromSave answers false: deleted at 0x0064ABCD
            }
            let ReadScriptEvent { event, script } = record.data.unwrap_or_else(|| ReadScriptEvent {
                event: crate::scripting::event_types::plain::empty(),
                script: None,
            });
            let queued = Queued { at, event, script };
            if record.id == LOCATION_EVENT {
                self.restore_location_event(record.target, queued);
            } else {
                self.queue_restored(record.target, queued);
            }
            // The record's caller (field 0x40F9, which `CAIEvent::ReadBaseFromSave` 0x0079BF60 reads into the
            // node's +0xC for every id), and its day where its milliseconds are outside a day.
            if let Some(last) = self.event_queue_mut().0.last_mut() {
                (last.2, last.3) = (record.caller, off);
            }
            kept += 1;
        }
        kept
    }
}
