//! `AIMaster`: the event queue of `CAIEvent`s (queueing, the two insert rules, the drain's turn, its save and load)
//! and the object pass's order and gates.

use crate::math::Vec3;
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::destroy;
use crate::world::state::object::ObjectType;
use crate::world::state::timer::DAY_MS;
use std::collections::HashSet;

/// What one turn of the drain took from the queue's front ([`World::next_due_event`]; `AIMaster::ProcessEvent`
/// 0x0064A8C0 hands each event to its target's handler, slot +0xC8).
#[derive(Debug)]
pub enum Due {
    /// An engine event its handler has taken already, with no script: a destroy (0xB, `CCObject::EventHandler`
    /// 0x00698A50), a creature's event 0x18.
    Handled,
    /// An area of effect's destroy (0xB), not yet delivered: `CCAreaOfEffectObject::EventHandler` (0x007E4A50), which
    /// may run the EXIT of each creature inside, so the caller delivers it with its script runner
    /// (`Functions::area_of_effect_destroy_event`).
    AreaOfEffectDestroy(u32),
    /// An event for the object's script, with the object it is delivered to.
    Script(u32, Box<Queued>),
}

/// The engine's event id 24 (`SavegameEventID`; `CMP EAX, 0x18` at 0x006A2630 in `CCCreature::EventHandler`,
/// 0x006A25C0): the creature handler's own, which places a creature.
pub const LOCATION_EVENT: i32 = 0x18;

/// The event types a save's queue keeps as plain records (`CAIEvent::ReadFromSave` 0x0079C0C0, its cases 6, 7, 0xB,
/// 0xC, 0xD, 0x10 and 0x1B at the switch 0x0079C0F0, read by `ReadBaseFromSave` 0x0079BF60): any other plain record is
/// deleted on load.
pub const SAVED_PLAIN_EVENTS: [i32; 7] = [6, 7, 0xB, 0xC, 0xD, 0x10, 0x1B];

/// The event types a save's queue keeps with their data (`CAIEvent::ReadFromSave` 0x0079C0C0, its cases 10 and 0x18 at
/// the switch 0x0079C0F0, read by `ReadFromSaveWithData` 0x0079C000): any other record with data is deleted on load.
/// The same two are the ones written with their data (`CAIEvent::WriteToSave` 0x0079BF10, its switch to
/// `WriteToSaveWithData` 0x0079BED0).
pub const SAVED_DATA_EVENTS: [i32; 2] = [SCRIPT_EVENT, LOCATION_EVENT];

/// The engine's script event id: `SignalEvent` (0x00657E40) and `DelayEvent` queue a script's event as type 10 (passed
/// to `AddEventDeltaTime`), the type `CCObject::EventHandler` (0x00698A50) runs a script for (its compare with 0xA),
/// and `CAIEvent::GetSaveStructType` (0x0079BDF0, its one case) gives it alone the script template.
pub const SCRIPT_EVENT: i32 = 10;

/// The engine's event id for a script the event itself names: `SetIndividualImpactAOEEvent` (0x0065C580) queues its
/// event as type 0x1D (`PUSH 0x1d` at 0x0065C71C), which `CCObject::EventHandler` (0x00698A50, `CMP EAX, 0x1d` at
/// 0x00698B2D) keeps as the object's current event and runs the script of its string 0 for
/// ([`crate::vm::events::event_handler_runs_named_script`](crate::scripting::events::event_handler_runs_named_script)).
/// A save writes it as any plain event, without its data (`CAIEvent::WriteToSave` 0x0079BF10), and a load deletes it
/// ([`SAVED_PLAIN_EVENTS`]).
pub const NAMED_SCRIPT_EVENT: i32 = 0x1D;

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
    /// A save's plain engine event read back (`EBAS`: ids 6, 7, 11, 12, 13, 16 and 27, read by 0x0079BF60 from its five
    /// fields), due `at`, for `target`, as `AIMaster::ProcessEvent` (0x0064A8C0) would deliver it to the target's
    /// `EventHandler` (slot 0xC8). `CCObject::EventHandler` (0x00698A50) acts on 11 alone, the destroy `DestroyObject`
    /// queues (0x00696A60), which comes back as it was: queued for the target ([`destroy`]). 6, 7, 12 and 13 reach no
    /// handler that does anything. 27 reaches the creature's (`CCCreature::EventHandler` 0x006A25C0, `CMP EAX, 0x1b` at
    /// 0x006A25CC, taken at 0x006A25D4), which calls the net layer's slot 0x40 with it (`CNetLayer::RemovePlayer`,
    /// which returns at once with no session; the call at 0x006A25D6) and runs no script, so it changes nothing a
    /// single-player game holds. 16 (0x10) is the item's: `CCItem::EventHandler` (0x00753B10, `param_1 == 0x10` at its
    /// head) uses one of its stack up, or destroys it below 2 ([`World::stack_uses_due`]); the creature's handler
    /// passes 16 on (0x006A2633 is taken) and `CCObject::EventHandler` ends without a case for it, so for any other
    /// target it comes to nothing. Those are put back as nothing.
    ///
    /// `CAIEvent::ReadFromSave` (0x0079C0C0) keeps a plain record only for the types [`SAVED_PLAIN_EVENTS`] lists (its
    /// switch at 0x0079C0F0, `ReadBaseFromSave` 0x0079BF60 called at 0x0079C0FA, five fields and no data); any other
    /// type answers false and `AIMaster::Load` (0x0064AAD0) deletes the event (slot 0 at 0x0064ABBF), so it is not
    /// queued and the next save does not write it. A kept id this world does not carry out (anything but 0xB and 0x10)
    /// is queued as it was read, so that the next save writes it again until it falls due. Answers whether it was kept.
    ///
    /// What those do when due, from the handlers' readings, with no data: `CCObject::EventHandler` (0x00698A50) returns
    /// at once for 1 and 0x1C (0x00698A63, 0x00698A8F), 8 and 0x13 (0x00698BBB) and 0xE (0x00698B8E), and for every id
    /// it has no case for (`!= 2` at 0x00698BA4), which covers 6, 7, 12 and 13; the area's (0x0067F180) and the
    /// module's (0x005FF850) do nothing with null data. The base handler's cases for 2, 3, 4, 5, 10 and 0x1D (slots
    /// 0xFC, 0xB0 and 0xB8, the effect calls and the scripts) and the creature's 0x18 are reached by a plain event;
    /// this world does not carry them out for a plain event, which nothing seen queues without data.
    ///
    /// `caller` is the event's caller (`CAIEvent` +0x14, the save's `caller`), which the next save writes again. Every
    /// id but the destroy (0xB) included, goes into the queue, as the list read back is ([`World::queue_restored`],
    /// which `GameModeLoading::UpdateGameLoad` calls at 0x006C820E), marked [`EventData::plain`]: it is never handed to
    /// a script, and is freed when due ([`World::stack_uses_due`]).
    pub fn restore_plain_event(&mut self, id: i32, caller: u32, target: u32, at: i64) -> bool {
        if !SAVED_PLAIN_EVENTS.contains(&id) {
            return false; // CAIEvent::ReadFromSave, the switch at 0x0079C0F0: deleted at 0x0064ABBF
        }
        let mut event = EventData::new(id);
        event.creator = caller;
        event.target = target;
        event.plain = Some(id);
        // As `AIMaster::Load` (0x0064AAD0) appends each event it reads (`AIEventList::PushBack`, the CALL at
        // 0x0064ABD9).
        self.queue_restored(
            target,
            Queued {
                at,
                event,
                script: None,
            },
        );
        true
    }

    /// The plain events due by now, taken off the queue in its order (`AIMaster::ProcessEvent` 0x0064A8C0 delivers and
    /// frees each): the 0x10 ones are `CCItem::EventHandler`'s (0x00753B10): an item that is in the world loses one of
    /// its stack ([`consume_one`](crate::game::items::inventory::consume_one), the stack set through the slot 0x1CC,
    /// 0x00752BA0), or, below 2, is taken from its holder and its destroy queued (slot 0x198 with 0, 0x00752C90). A
    /// target that is not there is dropped, as `AIMaster::ProcessEvent` drops an event no object answers (0x0064A9B5),
    /// and one that is not an item gets the base handler's nothing. The others do nothing here (see
    /// [`World::restore_plain_event`]). The event 0x1D ([`NAMED_SCRIPT_EVENT`]) is not one of them: it runs a script,
    /// so it stays for the drain.
    pub fn stack_uses_due(&mut self) {
        let now = self.world_ms();
        let (due, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.event_queue_mut().0)
                .into_iter()
                .partition(|(_, q, _, off)| {
                    q.event.plain.is_some_and(|id| {
                        id != LOCATION_EVENT && id != destroy::DESTROY_EVENT && id != NAMED_SCRIPT_EVENT
                    }) && (off.is_some() || q.at <= now)
                });
        self.event_queue_mut().0 = kept;
        for (target, q, ..) in due {
            if q.event.kind == 0x10 && self.get(target).is_some_and(|o| o.kind == ObjectType::Item) {
                self.with_installed_tables(|f| crate::game::items::inventory::consume_one(&mut f.game, target));
            }
        }
    }

    /// A save's engine event 24 read back (`SavegameEventID` 24, a script event's record, SCE1, read by 0x0079C000;
    /// DAOLib dev/SAVES.md), queued for `receiver` where the file had it (`AIMaster::Load` 0x0064AAD0 appends in file
    /// order), with its data's floats and objects. It stays in the world's one event queue, so a save writes it back in
    /// its place with its data (`CAIEvent::WriteToSave` 0x0079BF10: types 10 and 24 with their data). Nothing in the
    /// exe queues one (no caller of `AIMaster::AddEvent` 0x0064ACE0 or `AddEventDeltaTime` 0x0064A230 pushes 24), so a
    /// save is where it comes from. When it falls due, `CCCreature::EventHandler` (0x006A25C0) acts on it alone and
    /// runs no script (0x006A2633, event 0x18): see [`World::next_due_to`].
    pub fn restore_location_event(&mut self, receiver: u32, mut queued: Queued) {
        queued.event.plain = Some(LOCATION_EVENT);
        self.queue_restored(receiver, queued);
    }

    /// An engine event 24 falling due, as `CCCreature::EventHandler` (0x006A25C0, event 0x18 at 0x006A2633) handles it:
    /// floats 0, 1 and 2 of its data the place (0x006A263C..0x006A265B) and object 0 a creature (`GetCreatureById`
    /// 0x005D58C0); where that creature and the receiver's area (`CCObject::Area` 0x00695180) both exist (0x006A267F,
    /// 0x006A2683) the creature is placed there through its slot 0xF8 (`CCCreature::SetLocation` 0x006B6BC0 with (area,
    /// &place, 0), the call at 0x006A26AF), its facing kept; the data is then freed (0x006A26B3) and no script runs.
    /// One whose receiver is gone, or is not a creature, is dropped (`AIMaster::ProcessEvent` 0x0064A8C0 frees an event
    /// no object answers; any other object's handler passes 24 by).
    fn handle_location_event(&mut self, receiver: u32, event: &EventData) {
        let float = |i: usize| event.data.floats().get(i).copied().unwrap_or(0.0);
        let mover = event.data.objects().first().copied().unwrap_or(OBJECT_INVALID);
        let creature = |w: &Self, id: u32| w.get(id).is_some_and(|o| o.kind == ObjectType::Creature);
        if !creature(self, receiver) || !creature(self, mover) {
            return;
        }
        let Some(area) = self.area(receiver) else { return };
        let place = Vec3::from_array(std::array::from_fn(float));
        self.with_installed_tables(|f| {
            crate::game::commands::script_commands::class_set_location(
                &mut f.game,
                mover,
                area,
                place,
                crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
            );
        });
    }

    /// How many events are waiting, and the events queued since: a load drops those its own
    /// restoring raised (the engine's restore sends none).
    pub fn queue_len(&self) -> usize {
        self.event_queue().0.len()
    }

    pub fn truncate_queue(&mut self, len: usize) {
        self.event_queue_mut().0.truncate(len);
    }

    /// Every object's id in the order the world's pass updates them (`World_Update` 0x0064B010): the creatures the
    /// AIMaster's time slice ran this frame first, in the order it ran them (level 4, the controlled creature, then 3,
    /// the party, then 2 to 0, each level round-robin from its cursor), then the rest by id: the order in which a host
    /// with no loop of its own (a test, `World::advance_step`) takes the parts of the creatures' updates. The game's
    /// host runs each creature's update whole at its turn instead (`crate::world_update`).
    pub fn update_order(&self) -> Vec<u32> {
        let ran = self.slice().order();
        let mut out: Vec<u32> = ran.iter().copied().filter(|&id| self.get(id).is_some()).collect();
        let seen: HashSet<u32> = out.iter().copied().collect();
        out.extend(self.ids().into_iter().filter(|id| !seen.contains(id)));
        out
    }

    /// Whether a creature's update is skipped this frame: the world is held (a cutscene: the AIMaster pass 0x0064B010
    /// does not run, mode 5's slot 18 being false and the pass testing app+0x100 at 0x0064B01C; DAOLib
    /// dev/CUTSCENES.md), or the creature is frozen by a conversation (`Frozen`). Its commands, movement, perception,
    /// effects' ageing, regeneration, threat and decay all stand. A paused game updates none either. Nor does a mode
    /// whose slot 18 is false (a cutscene, a load, a movie, character creation, the party picker, the fixed camera):
    /// `GameModeController::Update` (0x00641F90) runs `ClientAIMaster::Update` and `World_Update` only when
    /// `GameMode::runs_world`.
    pub fn update_held(&self, id: u32) -> bool {
        !self.world_runs() || self.is_frozen(id)
    }

    /// Whether a creature's update does not run this frame for either reason: [`World::update_held`], or the AIMaster's
    /// time slice (`World_Update` 0x0064B010) left it out of the pass ([`crate::ai::ai_slice::begin_frame`]). What
    /// `CCCreature::Update` (0x006BE4B0) does, its perception, threat, regeneration, heartbeat, corpse decay and the
    /// commands' step, waits for the creature's turn.
    pub fn update_skipped(&self, id: u32) -> bool {
        self.update_held(id) || !self.slice().due(id)
    }

    /// The events waiting, each with the object it is delivered to, in the list's order, the front first (the next
    /// delivered): what a save writes (`AIMaster::Save`, 0x0064A9D0).
    pub fn pending_events(&self) -> Vec<(u32, &Queued)> {
        self.event_queue().0.iter().map(|(to, q, ..)| (*to, q)).collect()
    }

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

    /// The events given since the last take, for a test: [`Self::take_due_for_test`] without the objects.
    #[cfg(test)]
    pub(crate) fn take_due_events_for_test(&mut self) -> Vec<EventData> {
        self.take_due_for_test().into_iter().map(|(_, event)| event).collect()
    }

    /// The events given since the last take, each with the object it goes to, for a test that reads what the engine
    /// raised: the deliveries at once in the order raised ([`World::deliver_now`]: each has run, or found no script),
    /// then every event waiting, in the queue's order.
    #[cfg(test)]
    pub(crate) fn take_due_for_test(&mut self) -> Vec<(u32, EventData)> {
        let mut given = self.take_raised_now();
        given.extend(self.event_queue_mut().0.drain(..).map(|(to, q, ..)| (to, q.event)));
        given
    }

    /// The next event given to an object, for a test that reads what the engine raised: first the deliveries at once
    /// made since the last call, in the order raised ([`World::deliver_now`]), then the queue's due events as
    /// [`Self::next_due_to`] takes them.
    #[cfg(test)]
    pub(crate) fn next_given_to(&mut self) -> Option<(u32, Queued)> {
        if !self.script_delivery().raised_now.is_empty() {
            return Some(self.script_delivery_mut().raised_now.remove(0));
        }
        self.next_due_to()
    }

    /// What [`Self::take_due_for_test`] would take, left where it is: the deliveries at once since the last take, then
    /// the events waiting, each with the object it goes to.
    #[cfg(test)]
    pub(crate) fn given_events(&self) -> Vec<(u32, &Queued)> {
        let mut given: Vec<(u32, &Queued)> = self
            .script_delivery()
            .raised_now
            .iter()
            .map(|(to, q)| (*to, q))
            .collect();
        given.extend(self.pending_events());
        given
    }

    /// [`Self::next_given_to`] without the object.
    #[cfg(test)]
    pub(crate) fn next_given(&mut self) -> Option<Queued> {
        self.next_given_to().map(|(_, q)| q)
    }

    /// Queues an event for its time, delivered to its target: a queued event, due now or later, that only the drain
    /// delivers ([`Self::queue_to`]). So it goes through `AIMaster::AddEventDeltaTime` (0x0064ACE0) even when it is
    /// due now: `DelayEvent`, and `SignalEvent` without bProcessImmediate (AddEventDeltaTime(0, 0, ...) at
    /// 0x00657EDE). Only `AIMaster::Update` (0x0064AF00, the due loop 0x0064AE30 at 0x0064AF3C) delivers such an
    /// event, so it waits while the world is held (DAOLib dev/CUTSCENES.md, "What holds and what runs during a cut").
    pub fn queue(&mut self, queued: Queued) {
        let to = queued.event.target;
        self.queue_to(to, queued);
    }

    /// Queues an event for its time, delivered to `to` whatever its target field holds, as the
    /// engine's `AIMaster::AddEventDeltaTime` takes the object to run it apart from the event
    /// (PERCEPTION_APPEAR and ATTACK_IMPACT name another object as their target; an area of effect's ENTER and EXIT,
    /// whose target is the creature: `AIMaster::AddEventDeltaTime(0, 0, creature, aoe, 10, event)` at 0x00698850,
    /// aoe.rs). Due now or later, it is a queued event
    /// that only the drain delivers; a delivery at once is [`World::deliver_now`]'s.
    ///
    /// The entry's caller is the event's creator here and in the other entry points that name none; a script's
    /// `SignalEvent` and `DelayEvent` give their own ([`Self::add_event_delta_time_by`]).
    pub fn queue_to(&mut self, to: u32, queued: Queued) {
        let caller = queued.event.creator;
        self.push_queued(to, queued, caller);
    }

    /// The last event queued to `to`, taken back off the queue where it is of `kind`, for a test.
    #[cfg(test)]
    pub(crate) fn take_last_queued(&mut self, to: u32, kind: i32) -> Option<Queued> {
        let i = self.event_queue().0.iter().rposition(|(t, ..)| *t == to)?;
        (self.event_queue().0[i].1.event.plain.is_none() && self.event_queue().0[i].1.event.kind == kind)
            .then(|| self.event_queue_mut().0.remove(i).1)
    }

    /// `AIMaster::AddEventDeltaTime` (0x0064ACE0) with its delay as the exe takes it, whole days and milliseconds
    /// apart: `event` (to run `script` where one is given) queued to `to`, due the delay from now
    /// (`WorldTimer::AddTime` 0x00A35B90), waiting while the world is held. Nothing is queued, and false answered, when
    /// the milliseconds are not below a day (AddTime's -2, a signed compare, 0x0064AD32). Which end of its time the
    /// event goes to is decided by the milliseconds alone (0x0064AD56, `TEST EDI, EDI; JBE`): none goes through
    /// `AddEventNow`, behind the events due with it, whatever the days; any other, a negative count included, through
    /// `AddEventLater`, before them.
    ///
    /// The entry's caller (the function's third argument, kept in the node's +0xC) is the event's creator here;
    /// [`Self::add_event_delta_time_by`] takes another.
    pub fn add_event_delta_time(
        &mut self,
        to: u32,
        days: i32,
        ms: i32,
        event: EventData,
        script: Option<String>,
    ) -> bool {
        let caller = event.creator;
        self.add_event_delta_time_by(caller, to, days, ms, event, script)
    }

    /// [`Self::add_event_delta_time`] with the entry's caller given, the third argument of
    /// `AIMaster::AddEventDeltaTime` (0x0064ACE0), which `AddEventNow` (0x0064A630) and `AddEventLater` (0x0064A740)
    /// store in the new `CAIEvent`'s +0xC: the running script's object for `SIGNALEVENT` (0x00657E40, `MOV EDX,
    /// [ESI+8]` at 0x00657ED3) and `DELAYEVENT` (0x00657F30, `MOV ECX, [EBP+8]` at 0x00658064), whatever creator the
    /// event carries. A save writes it ([`Self::write_event_queue`]); the event's script is not told it
    /// (`CCObject::EventHandler` 0x00698A50 hands a script event's data alone to `RunEventScript` 0x00698960, and
    /// `GETEVENTCREATOR` 0x006582A0 reads the data's own +0x24).
    pub fn add_event_delta_time_by(
        &mut self,
        caller: u32,
        to: u32,
        days: i32,
        ms: i32,
        event: EventData,
        script: Option<String>,
    ) -> bool {
        if i64::from(ms) >= DAY_MS {
            return false;
        }
        // WorldTimer::AddTime (0x00A35B90): the days and the milliseconds added to the world time now, a carry past a
        // day made into the day; as one count of milliseconds the sum is the same moment.
        let at = self.world_ms() + i64::from(days) * DAY_MS + i64::from(ms);
        // AddTime carries a day where the time of day and the delay's milliseconds, added as an unsigned count, are not
        // below a day (0x00A35BB1..0x00A35BB9), and takes a day's milliseconds off: a sum below 0 is such a count, so
        // the pair kept is the day after with milliseconds still below 0, a time CompareTimes (0x00A35BE0, its range
        // test first) orders against no other.
        let (day, time_of_day) = self.world_timer();
        let off = (i64::from(time_of_day) + i64::from(ms) < 0).then(|| day.wrapping_add(days).wrapping_add(1));
        let queued = Queued { at, event, script };
        if ms == 0 {
            self.insert_now(to, queued, caller);
        } else {
            self.insert_later(to, queued, caller, off);
        }
        true
    }

    /// [`Self::add_event_delta_time`] with no delay and no script, the engine's many `AIMaster::AddEventDeltaTime`
    /// (0x0064ACE0) calls of a delay of 0: `event` queued to `to` through `AddEventNow` (0x0064A630), behind the events
    /// due now, its entry's caller the event's creator. A delay of 0 is below a day, so it is always queued.
    pub fn add_event_now(&mut self, to: u32, event: EventData) {
        self.add_event_now_by(event.creator, to, event);
    }

    /// [`Self::add_event_now`] with the entry's caller given ([`Self::add_event_delta_time_by`]).
    pub fn add_event_now_by(&mut self, caller: u32, to: u32, event: EventData) {
        self.add_event_delta_time_by(caller, to, 0, 0, event, None);
    }

    /// Puts an event in the queue by the engine's rule. The queue is the AI master's one list, ordered by time (the
    /// front is delivered first). An event due now (`at` is the world's time) goes through `AddEventNow`, any other
    /// through `AddEventLater`: the choice `AIMaster::AddEventDeltaTime` (0x0064ACE0) makes, a delay of exactly 0
    /// to Now (0x0064AD56) and the rest, a past time included, to Later. Every entry is one the exe queued: only the
    /// drain (`AIMaster::UpdateState` 0x0064AE30) delivers it, in a frame that runs the world. A delivery at once is
    /// never here ([`World::deliver_now`]).
    fn push_queued(&mut self, to: u32, queued: Queued, caller: u32) {
        if queued.at == self.world_ms() {
            self.insert_now(to, queued, caller);
        } else {
            self.insert_later(to, queued, caller, None);
        }
    }

    /// `AddEventLater` (0x0064A740; the client master's 0x00649FA0): the new event goes before every queued event of
    /// its time (the scan runs from the back and stops after the first strictly earlier, `CompareTimes` 0x00A35BE0
    /// answering -1), so events due together come out newest first. Times compare as the engine's do, day first and
    /// then the time of day, here the one count of whole milliseconds ([`World::world_ms`]). The scan is the exe's walk
    /// itself, not a search of a sorted queue: one read back from a save keeps the file's order
    /// ([`World::queue_restored`]).
    ///
    /// `off` is the day of a due time whose milliseconds are outside a day (the queue's last field, world.rs). The
    /// compare answers -2 with such a time on either side, never the -1 the walk stops at: a new event so timed finds
    /// no stop and goes to the very front (`PushFront` 0x0064A580, the CALL at 0x0064A82E), and a queued one is passed
    /// by, so a later event with nothing earlier behind that one goes in front of it too.
    fn insert_later(&mut self, to: u32, queued: Queued, caller: u32, off: Option<i32>) {
        let at = if off.is_some() {
            0
        } else {
            self.event_queue()
                .0
                .iter()
                .rposition(|(_, q, _, other)| other.is_none() && q.at < queued.at)
                .map_or(0, |earlier| earlier + 1)
        };
        self.event_queue_mut().0.insert(at, (to, queued, caller, off));
    }

    /// `AddEventNow` (0x0064A630; the client master's 0x00649E40): the new event goes after every queued event of its
    /// time (the scan runs from the front and stops at the first strictly later, `CompareTimes` answering +1), so
    /// events due together come out oldest first, behind any `AddEventLater` event of that time. A queued event whose
    /// milliseconds are outside a day is never that stop (the compare answers -2 for it, [`Self::insert_later`]). The
    /// new event's own are within one: its delay has none, so its time of day is the world timer's.
    fn insert_now(&mut self, to: u32, queued: Queued, caller: u32) {
        let at = self
            .event_queue()
            .0
            .iter()
            .position(|(_, q, _, off)| off.is_none() && q.at > queued.at)
            .unwrap_or(self.event_queue().0.len());
        self.event_queue_mut().0.insert(at, (to, queued, caller, None));
    }

    /// An event read back from a save, appended in file order (`AIMaster::Load` 0x0064AAD0 reads the list 0x40F6
    /// element by element and `AIEventList::PushBack`s each, the CALL at 0x0064ABD9, with no time comparison): put at
    /// the queue's back whatever its time, so a file not in time order stays as it is, and the later inserts walk it as
    /// the exe's do. Its caller is the event's creator; [`World::load`] gives the record's own.
    pub fn queue_restored(&mut self, to: u32, queued: Queued) {
        let caller = queued.event.creator;
        self.event_queue_mut().0.push((to, queued, caller, None)); // AIEventList::PushBack, CALL 0x0064ABD9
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
            let ReadScriptEvent { event, script } = record.data.unwrap_or(ReadScriptEvent {
                event: EventData::new(0),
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

    /// Whether an event of this kind waits in the queue (a load ends its game mode when its last event has run).
    pub fn has_queued(&self, kind: i32) -> bool {
        self.event_queue()
            .0
            .iter()
            .any(|(_, q, ..)| q.event.plain.is_none() && q.event.kind == kind)
    }

    /// The destroy events due by now, delivered ahead of the queue's other events, which are left: a test's shorthand
    /// for the drain where only the destroys are looked at. The drain itself takes each at its place
    /// ([`Self::next_due_event`]).
    #[cfg(test)]
    pub(crate) fn destroy_due(&mut self) {
        let now = self.world_ms();
        let (due, kept): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.event_queue_mut().0)
                .into_iter()
                .partition(|(to, q, ..)| {
                    q.event.plain == Some(destroy::DESTROY_EVENT)
                        && q.at <= now
                        && self.get(*to).is_none_or(|o| o.kind != ObjectType::AreaOfEffect)
                });
        self.event_queue_mut().0 = kept;
        for (id, ..) in due {
            destroy::deliver(self, id);
        }
    }

    /// Takes the next event due by now that runs a script: the front of the time-ordered queue, where it is due
    /// ([`Self::is_front_event_due`]; see `insert_later` and `insert_now` for the order of events due together), the
    /// engine events before it delivered on the way, each at its place ([`Self::next_due_event`]). While the world is
    /// held only those delivered at once are (`held`).
    pub fn next_due(&mut self) -> Option<Queued> {
        self.next_due_to().map(|(_, q)| q)
    }

    /// The next event due, as `next_due`, with the object it is delivered to. An area of effect's destroy met on the
    /// way is delivered with no script runner, so the EXITs its removal raises are queued (a test, a host without
    /// scripts; the frame's drain delivers it with its runner, `events::dispatch`).
    pub fn next_due_to(&mut self) -> Option<(u32, Queued)> {
        loop {
            match self.next_due_event()? {
                Due::Handled => {}
                Due::AreaOfEffectDestroy(aoe) => {
                    self.with_installed_tables(|f| {
                        crate::game::combat::aoe::area_of_effect_destroy_event(&mut f.game, aoe);
                    });
                }
                Due::Script(to, queued) => return Some((to, *queued)),
            }
        }
    }

    /// One turn of the drain's loop in `AIMaster::UpdateState` (0x0064AE30): while an event is pending (`EventPending`
    /// 0x0064A850, [`Self::is_front_event_due`]) the front is popped (`PopEvent` 0x0064A8A0, the call at 0x0064AEC4)
    /// and delivered (`AIMaster::ProcessEvent` 0x0064A8C0, the call at 0x0064AED4), whatever its kind: a destroy (0xB)
    /// is an event at its place in the list as any other, so the events queued to an object ahead of its destroy reach
    /// it first, and each event taken is one the budget's test stood before. None when none is due.
    ///
    /// The engine events whose handler needs nothing of the caller are delivered here and answered as [`Due::Handled`]:
    /// the destroy of any object but an area of effect ([`destroy::deliver`]) and a creature's event 0x18
    /// ([`Self::handle_location_event`]). The rest are the caller's to deliver.
    pub fn next_due_event(&mut self) -> Option<Due> {
        self.stack_uses_due();
        let Some(at) = self.is_front_event_due() else {
            self.load_step_pause(None); // GameModeLoading::Update's AreaLoadSteps, CALL 0x006C9705
            return None;
        };
        let (to, queued, ..) = self.event_queue_mut().0.remove(at);
        Some(match queued.event.plain {
            // An engine event is the creature handler's own and runs no script, in the queue's order (0x006A2633).
            Some(LOCATION_EVENT) => {
                self.handle_location_event(to, &queued.event); // ProcessEvent's call of slot 0xC8, 0x0064A950
                Due::Handled
            }
            Some(destroy::DESTROY_EVENT) => {
                if self.get(to).is_some_and(|o| o.kind == ObjectType::AreaOfEffect) {
                    Due::AreaOfEffectDestroy(to) // CCAreaOfEffectObject::EventHandler, 0x007E4A50
                } else {
                    destroy::deliver(self, to);
                    Due::Handled
                }
            }
            _ => {
                self.load_step_pause(Some(queued.event.kind)); // AreaLoadSteps, CALL 0x006C9705
                Due::Script(to, Box::new(queued))
            }
        })
    }

    /// `ClientAIMaster::IsFrontEventDue` (0x006499D0), the server's `AIMaster::EventPending` (0x0064A850) alike: the
    /// front event, where it is due by now (`CompareTimes` 0x00A35BE0 answering 0 or less, `SETLE` at 0x00649A0D), and
    /// none with the queue empty (0x006499D4). Only the front is looked at: a due event behind one not yet due waits
    /// for it, as in a queue a save left out of order ([`World::queue_restored`]). The front is the first event this
    /// drain hands on: while the world is held every event waits; and the world map's load step holds its kinds.
    fn is_front_event_due(&self) -> Option<usize> {
        if self.world_held() {
            return None; // AIMaster::UpdateObjects returns at the stopped byte, 0x0064B01C
        }
        let front = self
            .event_queue()
            .0
            .iter()
            .position(|(_, q, ..)| !self.world_map_holds(q.event.kind))?; // load step 7, 0x006C91F2
        // A time whose milliseconds are outside a day compares -2, which is not above 0: due (`SETLE`, 0x0064A894).
        (self.event_queue().0[front].3.is_some() || self.event_queue().0[front].1.at <= self.world_ms())
            .then_some(front)
    }
}
