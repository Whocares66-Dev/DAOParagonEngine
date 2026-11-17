//! `AIMaster`: the event queue of `CAIEvent`s (queueing, the two insert rules, the drain's turn, its save and load)
//! and the object pass's order and gates.

use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::scripting::events::Queued;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::destroy;
use crate::world::state::object::ObjectType;
use crate::world::state::timer::DAY_MS;
use std::collections::HashSet;

/// What one turn of the drain took from the queue's front ([`World::next_due_event`]; `AIMaster::ProcessEvent` 0x0064A8C0
/// hands each event to its target's handler, slot +0xC8).
#[derive(Debug)]
pub enum Due {
    /// An engine event its handler has taken already, with no script: a destroy (0xB, `CCObject::EventHandler`
    /// 0x00698A50), a creature's event 0x18.
    Handled,
    /// An area of effect's destroy (0xB), not yet delivered: `CCAreaOfEffectObject::EventHandler` (0x007E4A50), which may
    /// run the EXIT of each creature inside, so the caller delivers it with its script runner
    /// (`Functions::area_of_effect_destroy_event`).
    AreaOfEffectDestroy(u32),
    /// An event for the object's script, with the object it is delivered to.
    Script(u32, Box<Queued>),
}

/// The engine's event id 24 (`SavegameEventID`; `CMP EAX, 0x18` at 0x006A2630 in `CCCreature::EventHandler`, 0x006A25C0):
/// the creature handler's own, which places a creature.
pub const LOCATION_EVENT: i32 = 0x18;

/// The event types a save's queue keeps as plain records (`CAIEvent::ReadFromSave` 0x0079C0C0, its cases 6, 7, 0xB, 0xC, 0xD,
/// 0x10 and 0x1B at the switch 0x0079C0F0, read by `ReadBaseFromSave` 0x0079BF60): any other plain record is deleted on load.
pub const SAVED_PLAIN_EVENTS: [i32; 7] = [6, 7, 0xB, 0xC, 0xD, 0x10, 0x1B];

/// The event types a save's queue keeps with their data (`CAIEvent::ReadFromSave` 0x0079C0C0, its cases 10 and 0x18 at the
/// switch 0x0079C0F0, read by `ReadFromSaveWithData` 0x0079C000): any other record with data is deleted on load. The same
/// two are the ones written with their data (`CAIEvent::WriteToSave` 0x0079BF10, its switch to `WriteToSaveWithData`
/// 0x0079BED0).
pub const SAVED_DATA_EVENTS: [i32; 2] = [SCRIPT_EVENT, LOCATION_EVENT];

/// The engine's script event id: `SignalEvent` (0x00657E40) and `DelayEvent` queue a script's event as type 10 (passed to
/// `AddEventDeltaTime`), the type `CCObject::EventHandler` (0x00698A50) runs a script for (its compare with 0xA), and
/// `CAIEvent::GetSaveStructType` (0x0079BDF0, its one case) gives it alone the script template.
pub const SCRIPT_EVENT: i32 = 10;

/// The engine's event id for a script the event itself names: `SetIndividualImpactAOEEvent` (0x0065C580) queues its event
/// as type 0x1D (`PUSH 0x1d` at 0x0065C71C), which `CCObject::EventHandler` (0x00698A50, `CMP EAX, 0x1d` at 0x00698B2D)
/// keeps as the object's current event and runs the script of its string 0 for
/// ([`crate::vm::events::event_handler_runs_named_script`]). A save writes it as any plain event, without its data
/// (`CAIEvent::WriteToSave` 0x0079BF10), and a load deletes it ([`SAVED_PLAIN_EVENTS`]).
pub const NAMED_SCRIPT_EVENT: i32 = 0x1D;

/// One queued event as `AIMaster::WriteEventQueue` (0x0064A9D0) writes it, by `CAIEvent::WriteToSave` (0x0079BF10).
#[derive(Clone, Copy, Debug)]
pub struct WrittenEvent<'a> {
    /// Its template (`CAIEvent::GetSaveStructType` 0x0079BDF0): the script one (ESCR) for id 10 alone, the base one (EBAS)
    /// for every other.
    pub script_template: bool,
    /// Its due day and milliseconds of the world timer (the node's +4 and +8, `WriteBaseToSave` 0x0079BE40), as they are,
    /// one already due included.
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
/// `CAIEvent::ReadFromSave` (0x0079C0C0) reads it: the five base fields (`ReadBaseFromSave` 0x0079BF60, fields 0x40F7 to
/// 0x40FB) and, where the record has one, its script event (field 0x410A, `ReadFromSaveWithData` 0x0079C000).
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
    pub event: crate::scripting::events::EventData,
    pub script: Option<String>,
}

impl World {
    /// A save's plain engine event read back (`EBAS`: ids 6, 7, 11, 12, 13, 16 and 27, read by 0x0079BF60 from its five
    /// fields), due `at`, for `target`, as `AIMaster::ProcessEvent` (0x0064A8C0) would deliver it to the target's
    /// `EventHandler` (slot 0xC8). `CCObject::EventHandler` (0x00698A50) acts on 11 alone, the destroy `DestroyObject` queues
    /// (0x00696A60), which comes back as it was: queued for the target ([`destroy`]). 6, 7, 12 and 13 reach no
    /// handler that does anything. 27 reaches the creature's (`CCCreature::EventHandler` 0x006A25C0, `CMP EAX, 0x1b` at
    /// 0x006A25CC, taken at 0x006A25D4), which calls the net layer's slot 0x40 with it (`CNetLayer::RemovePlayer`, which
    /// returns at once with no session; the call at 0x006A25D6) and runs no script, so it changes nothing a single-player
    /// game holds. 16 (0x10) is the item's: `CCItem::EventHandler` (0x00753B10, `param_1 == 0x10` at its head) uses one of
    /// its stack up, or destroys it below 2 ([`World::stack_uses_due`]); the creature's handler passes 16 on (0x006A2633 is
    /// taken) and `CCObject::EventHandler` ends without a case for it, so for any other target it comes to nothing. Those
    /// are put back as nothing.
    ///
    /// `CAIEvent::ReadFromSave` (0x0079C0C0) keeps a plain record only for the types [`SAVED_PLAIN_EVENTS`] lists (its switch at
    /// 0x0079C0F0, `ReadBaseFromSave` 0x0079BF60 called at 0x0079C0FA, five fields and no data); any other type answers false
    /// and `AIMaster::Load` (0x0064AAD0) deletes the event (slot 0 at 0x0064ABBF), so it is not queued and the next save
    /// does not write it. A kept id this world does not carry out (anything but 0xB and 0x10) is queued as it was read, so
    /// that the next save writes it again until it falls due. Answers whether it was kept.
    ///
    /// What those do when due, from the handlers' readings, with no data: `CCObject::EventHandler` (0x00698A50) returns at
    /// once for 1 and 0x1C (0x00698A63, 0x00698A8F), 8 and 0x13 (0x00698BBB) and 0xE (0x00698B8E), and for every id it has no
    /// case for (`!= 2` at 0x00698BA4), which covers 6, 7, 12 and 13; the area's (0x0067F180) and the module's
    /// (0x005FF850) do nothing with null data. The base handler's cases for 2, 3, 4, 5, 10 and 0x1D (slots 0xFC, 0xB0 and 0xB8, the
    /// effect calls and the scripts) and the creature's 0x18 are reached by a plain event; this world does not carry
    /// them out for a plain event, which nothing seen queues without data.
    ///
    /// `caller` is the event's caller (`CAIEvent` +0x14, the save's `caller`), which the next save writes again. Every id but
    /// the destroy (0xB) included, goes into the queue, as the list read
    /// back is ([`World::queue_restored`], which `GameModeLoading::UpdateGameLoad` calls at 0x006C820E), marked [`EventData::plain`]: it is never handed to a script, and is freed when due
    /// ([`World::stack_uses_due`]).
    pub fn restore_plain_event(&mut self, id: i32, caller: u32, target: u32, at: f64) -> bool {
        if !SAVED_PLAIN_EVENTS.contains(&id) {
            return false; // CAIEvent::ReadFromSave, the switch at 0x0079C0F0: deleted at 0x0064ABBF
        }
        {
            let mut event = crate::scripting::events::EventData::new(id);
            event.creator = caller;
            event.target = target;
            event.plain = Some(id);
            // As `AIMaster::Load` (0x0064AAD0) appends each event it reads (`AIEventList::PushBack`, the call at 0x0064ABD9).
            self.queue_restored(
                target,
                Queued {
                    at,
                    event,
                    script: None,
                },
            );
        }
        true
    }

    /// The plain events due by now, taken off the queue in its order (`AIMaster::ProcessEvent` 0x0064A8C0 delivers and frees
    /// each): the 0x10 ones are `CCItem::EventHandler`'s (0x00753B10): an item that is in
    /// the world loses one of its stack ([`crate::vm::functions::Functions::consume_one`], the stack set through the slot
    /// 0x1CC, 0x00752BA0), or, below 2, is taken from its holder and its destroy queued (slot 0x198 with 0, 0x00752C90). A target that is not
    /// there is dropped, as `AIMaster::ProcessEvent` drops an event no object answers (0x0064A9B5), and one that is not an
    /// item gets the base handler's nothing. The others do nothing here (see [`World::restore_plain_event`]). The event
    /// 0x1D ([`NAMED_SCRIPT_EVENT`]) is not one of them: it runs a script, so it stays for the drain.
    pub fn stack_uses_due(&mut self) {
        let now = self.now;
        let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue).into_iter().partition(|(_, q, ..)| {
            q.event
                .plain
                .is_some_and(|id| id != LOCATION_EVENT && id != destroy::DESTROY_EVENT && id != NAMED_SCRIPT_EVENT)
                && q.at <= now
        });
        self.queue = kept;
        for (target, q, ..) in due {
            if q.event.kind == 0x10 && self.get(target).is_some_and(|o| o.kind == ObjectType::Item) {
                crate::scripting::commands::Functions::new(self).consume_one(target);
            }
        }
    }

    /// A save's engine event 24 read back (`SavegameEventID` 24, a script event's record, SCE1, read by 0x0079C000; DAOLib
    /// dev/SAVES.md), queued for `receiver` where the file had it (`AIMaster::Load` 0x0064AAD0 appends in file order), with
    /// its data's floats and objects. It stays in the world's one event queue, so a save writes it back in its place with
    /// its data (`CAIEvent::WriteToSave` 0x0079BF10: types 10 and 24 with their data). Nothing in the exe queues one (no
    /// caller of `AIMaster::AddEvent` 0x0064ACE0 or `AddEventDeltaTime` 0x0064A230 pushes 24), so a save is where it comes
    /// from. When it falls due, `CCCreature::EventHandler` (0x006A25C0) acts on it alone and runs no script (0x006A2633,
    /// event 0x18): see [`World::next_due_to`].
    pub fn restore_location_event(&mut self, receiver: u32, mut queued: Queued) {
        queued.event.plain = Some(LOCATION_EVENT);
        self.queue_restored(receiver, queued);
    }

    /// An engine event 24 falling due, as `CCCreature::EventHandler` (0x006A25C0, event 0x18 at 0x006A2633) handles it:
    /// floats 0, 1 and 2 of its data the place (0x006A263C..0x006A265B) and object 0 a creature (`GetCreatureById`
    /// 0x005D58C0); where that creature and the receiver's area (`CCObject::Area` 0x00695180) both exist (0x006A267F,
    /// 0x006A2683) the creature is placed there through its slot 0xF8 (`CCCreature::SetLocation` 0x006B6BC0 with
    /// (area, &place, 0), the call at 0x006A26AF), its facing kept; the data is then freed (0x006A26B3) and no script runs.
    /// One whose receiver is gone, or is not a creature, is dropped (`AIMaster::ProcessEvent` 0x0064A8C0 frees an event no
    /// object answers; any other object's handler passes 24 by).
    fn handle_location_event(&mut self, receiver: u32, event: &EventData) {
        let float = |i: usize| event.floats.get(i).copied().unwrap_or(0.0);
        let mover = event.objects.first().copied().unwrap_or(OBJECT_INVALID);
        let creature = |w: &World, id: u32| w.get(id).is_some_and(|o| o.kind == ObjectType::Creature);
        if !creature(self, receiver) || !creature(self, mover) {
            return;
        }
        let Some(area) = self.area(receiver) else { return };
        let place = Vec3::from_array(std::array::from_fn(float));
        crate::game::commands::script_commands::set_location(
            &mut crate::scripting::commands::Functions::new(self),
            mover,
            area,
            place,
            crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
        );
    }

    /// How many events are waiting, and the events queued since: a load drops those its own
    /// restoring raised (the engine's restore sends none).
    pub fn queue_len(&self) -> usize {
        self.queue.len()
    }

    pub fn truncate_queue(&mut self, len: usize) {
        self.queue.truncate(len);
    }

    /// Every object's id in the order the world's pass updates them (`World_Update` 0x0064B010): the creatures the AIMaster's
    /// time slice ran this frame first, in the order it ran them (level 4, the controlled creature, then 3, the party, then
    /// 2 to 0, each level round-robin from its cursor), then the rest by id: the order in which a host with no loop of its own
    /// (a test, `World::advance_step`) takes the parts of the creatures' updates. The game's host runs each creature's update
    /// whole at its turn instead (`crate::world_update`).
    pub fn update_order(&self) -> Vec<u32> {
        let ran = self.slice.order();
        let mut out: Vec<u32> = ran.iter().copied().filter(|id| self.objects.contains_key(id)).collect();
        let seen: HashSet<u32> = out.iter().copied().collect();
        out.extend(self.ids().into_iter().filter(|id| !seen.contains(id)));
        out
    }

    /// Whether a creature's update is skipped this frame: the world is held (a cutscene: the AIMaster pass 0x0064B010 does
    /// not run, mode 5's slot 18 being false and the pass testing app+0x100 at 0x0064B01C; DAOLib dev/CUTSCENES.md), or the
    /// creature is frozen by a conversation (`frozen`). Its commands, movement, perception, effects' ageing, regeneration,
    /// threat and decay all stand. A paused game updates none either. Nor does a mode whose slot 18 is false (a cutscene, a
    /// load, a movie, character creation, the party picker, the fixed camera): `GameModeController::Update` (0x00641F90) runs
    /// `ClientAIMaster::Update` and `World_Update` only when `GameMode::runs_world`.
    pub fn update_held(&self, id: u32) -> bool {
        !self.game_mode_controller.runs_world() || self.held || self.paused || self.is_frozen(id)
    }

    /// Whether a creature's update does not run this frame for either reason: [`World::update_held`], or the AIMaster's time
    /// slice (`World_Update` 0x0064B010) left it out of the pass ([`crate::ai::ai_slice::begin_frame`]). What `CCCreature::Update`
    /// (0x006BE4B0) does, its perception, threat, regeneration, heartbeat, corpse decay and the commands' step, waits for the
    /// creature's turn.
    pub fn update_skipped(&self, id: u32) -> bool {
        self.update_held(id) || !self.slice.due(id)
    }

    /// The events waiting, each with the object it is delivered to, in the list's order, the front first (the next delivered): what a save writes
    /// (`AIMaster::Save`, 0x0064A9D0).
    pub fn pending_events(&self) -> Vec<(u32, &Queued)> {
        self.queue.iter().map(|(to, q, ..)| (*to, q)).collect()
    }

    /// `AIMaster::WriteEventQueue` (0x0064A9D0): every queued event, whatever its id, one record each in the list's order
    /// from the front (`GetFrontNode` 0x00A3BB80, `StepForward` 0x00A3BB90), each as `CAIEvent::WriteToSave` (0x0079BF10)
    /// writes it: its template by its id ([`WrittenEvent::script_template`]), its due time as it stands, past or not, its
    /// caller, the object it goes to and its id, and its data for ids 10 and 24.
    ///
    /// The caller (the node's +0xC, field 0x40F9, `WriteBaseToSave` 0x0079BE40) is the object the event was queued by,
    /// kept apart from the data's creator: what a save gave it ([`World::load`]), the running script's object for
    /// `SignalEvent` and `DelayEvent` ([`World::add_event_delta_time_by`]), and the event's creator for the entry points
    /// that name no other ([`World::queue_to`]).
    pub fn write_event_queue(&self) -> Vec<WrittenEvent<'_>> {
        self.queue
            .iter()
            .map(|(to, q, _, caller)| {
                let id = q.event.plain.unwrap_or(SCRIPT_EVENT);
                let (day, time) = self.timer_after(q.at - self.now);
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

    /// The events waiting, taken, for a test.
    #[cfg(test)]
    pub(crate) fn take_due_events_for_test(&mut self) -> Vec<crate::scripting::events::EventData> {
        self.queue.drain(..).map(|(_, q, ..)| q.event).collect()
    }

    /// The events waiting, taken with the object each is to be delivered to, for a test.
    #[cfg(test)]
    pub(crate) fn take_due_for_test(&mut self) -> Vec<(u32, crate::scripting::events::EventData)> {
        self.queue.drain(..).map(|(to, q, ..)| (to, q.event)).collect()
    }

    /// Queues an event for its time, delivered to its target.
    pub fn queue(&mut self, queued: Queued) {
        let to = queued.event.target;
        self.queue_to(to, queued);
    }

    /// Queues an event for its time, delivered to `to` whatever its target field holds, as the
    /// engine's `AIMaster::AddEventDeltaTime` takes the object to run it apart from the event
    /// (PERCEPTION_APPEAR and ATTACK_IMPACT name another object as their target). One due now stands for the engine's
    /// delivery at once (`AIMaster::DeliverNow`, 0x0064AD80), which a held world still makes; one due later is a delayed
    /// one, which waits while the world is held.
    ///
    /// The entry's caller is the event's creator here and in the other entry points that name none; a script's
    /// `SignalEvent` and `DelayEvent` give their own ([`Self::add_event_delta_time_by`]).
    pub fn queue_to(&mut self, to: u32, queued: Queued) {
        let exe_queued = queued.at > self.now;
        let caller = queued.event.creator;
        self.push_queued(to, queued, exe_queued, caller);
    }

    /// Queues an event through `AIMaster::AddEventDeltaTime` (0x0064ACE0) even when it is due now: `DelayEvent`, and
    /// `SignalEvent` without bProcessImmediate (AddEventDeltaTime(0, 0, ...) at 0x00657EDE). Only `AIMaster::Update`
    /// (0x0064AF00, the due loop 0x0064AE30 at 0x0064AF3C) delivers such an event, so it waits while the world is held
    /// (DAOLib dev/CUTSCENES.md, "What holds and what runs during a cut").
    pub fn queue_delayed(&mut self, queued: Queued) {
        let to = queued.event.target;
        let caller = queued.event.creator;
        self.push_queued(to, queued, true, caller);
    }

    /// The last event queued to `to`, taken back off the queue where it is of `kind`: an end's COMMAND_COMPLETE that is
    /// to run at once rather than wait for the next drain (`events::end_finished_command`).
    pub(crate) fn take_last_queued(&mut self, to: u32, kind: i32) -> Option<Queued> {
        let i = self.queue.iter().rposition(|(t, ..)| *t == to)?;
        (self.queue[i].1.event.plain.is_none() && self.queue[i].1.event.kind == kind).then(|| self.queue.remove(i).1)
    }

    /// `queue_delayed` to `to` whatever the event's target: an area of effect's ENTER and EXIT, whose target is the
    /// creature (`AIMaster::AddEventDeltaTime(0, 0, creature, aoe, 10, event)` at 0x00698850; aoe.rs).
    pub(crate) fn queue_delayed_to(&mut self, to: u32, queued: Queued) {
        let caller = queued.event.creator;
        self.push_queued(to, queued, true, caller);
    }

    /// `AIMaster::AddEventDeltaTime` (0x0064ACE0) with its delay as the exe takes it, whole days and milliseconds apart:
    /// `event` (to run `script` where one is given) queued to `to`, due the delay from now (`WorldTimer::AddTime` 0x00A35B90),
    /// waiting while the world is held. Nothing is queued, and false answered, when the milliseconds are not below a day
    /// (AddTime's -2, a signed compare, 0x0064AD32). Which end of its time the event goes to is decided by the milliseconds
    /// alone (0x0064AD56, `TEST EDI, EDI; JBE`): none goes through `AddEventNow`, behind the events due with it, whatever the
    /// days; any other, a negative count included, through `AddEventLater`, before them.
    ///
    /// The entry's caller (the function's third argument, kept in the node's +0xC) is the event's creator here;
    /// [`Self::add_event_delta_time_by`] takes another.
    pub fn add_event_delta_time(
        &mut self,
        to: u32,
        days: i32,
        ms: i32,
        event: crate::scripting::events::EventData,
        script: Option<String>,
    ) -> bool {
        let caller = event.creator;
        self.add_event_delta_time_by(caller, to, days, ms, event, script)
    }

    /// [`Self::add_event_delta_time`] with the entry's caller given, the third argument of `AIMaster::AddEventDeltaTime`
    /// (0x0064ACE0), which `AddEventNow` (0x0064A630) and `AddEventLater` (0x0064A740) store in the new `CAIEvent`'s +0xC:
    /// the running script's object for `SIGNALEVENT` (0x00657E40, `MOV EDX, [ESI+8]` at 0x00657ED3) and `DELAYEVENT`
    /// (0x00657F30, `MOV ECX, [EBP+8]` at 0x00658064), whatever creator the event carries. A save writes it
    /// ([`Self::write_event_queue`]); the event's script is not told it (`CCObject::EventHandler` 0x00698A50 hands a script
    /// event's data alone to `RunEventScript` 0x00698960, and `GETEVENTCREATOR` 0x006582A0 reads the data's own +0x24).
    pub fn add_event_delta_time_by(
        &mut self,
        caller: u32,
        to: u32,
        days: i32,
        ms: i32,
        event: crate::scripting::events::EventData,
        script: Option<String>,
    ) -> bool {
        if i64::from(ms) >= DAY_MS {
            return false;
        }
        let at = self.now + (i64::from(days) * DAY_MS + i64::from(ms)) as f64 / 1000.0;
        let queued = Queued { at, event, script };
        if ms == 0 {
            self.insert_now(to, queued, true, caller);
        } else {
            self.insert_later(to, queued, true, caller);
        }
        true
    }

    /// Puts an event in the queue by the engine's rule. The queue is the AI master's one list, ordered by time (the
    /// front is delivered first). An event due now (`at` is the world's time) goes through `AddEventNow`, any other
    /// through `AddEventLater`: the choice `AIMaster::AddEventDeltaTime` (0x0064ACE0) makes, a delay of exactly 0
    /// to Now (0x0064AD56) and the rest, a past time included, to Later. `exe_queued` has no bearing on the order: it says
    /// whose entry this is. True: the exe queued it (`AddEventDeltaTime`), and only the drain (`AIMaster::UpdateState`
    /// 0x0064AE30) delivers it, so it waits while the world is held or the frame does not drain. False: the exe makes
    /// this delivery at once (`AIMaster::DeliverNow` 0x0064AD80 makes the event and calls `ProcessEvent` 0x0064A8C0
    /// with no test of the pause or the mode), and the entry sits on this queue only because its caller had no script
    /// runner; a held world and a frame that does not drain still deliver it ([`Self::take_delivery_at_once`]). The
    /// false entries are a bridge: they go when the frame's spine gives "run this event now" its one owner (#350). Paths that queue an
    /// event due now without AddEventDeltaTime (an engine event raised in a handler, a SPAWN) are taken as
    /// `AddEventNow` (DAOLib dev/PARTY.md names it for the engine's event 104): the same queue and order either way, as
    /// `AddEventDeltaTime` sends a delay of 0 to `AddEventNow` (0x0064ACE0 -> 0x0064A630).
    fn push_queued(&mut self, to: u32, queued: Queued, exe_queued: bool, caller: u32) {
        if queued.at == self.now {
            self.insert_now(to, queued, exe_queued, caller);
        } else {
            self.insert_later(to, queued, exe_queued, caller);
        }
    }

    /// `AddEventLater` (0x0064A740; the client master's 0x00649FA0): the new event goes before every queued event of
    /// its time (the scan runs from the back and stops after the first strictly earlier, `CompareTimes` 0x00A35BE0
    /// answering -1), so events due together come out newest first. Times compare as the engine's do, day first and
    /// then the time of day, here the one count of seconds.
    /// The scan is the exe's walk itself, not a search of a sorted queue: one read back from a save keeps the file's order
    /// ([`World::queue_restored`]).
    fn insert_later(&mut self, to: u32, queued: Queued, exe_queued: bool, caller: u32) {
        let at = self
            .queue
            .iter()
            .rposition(|(_, q, ..)| q.at.total_cmp(&queued.at).is_lt())
            .map_or(0, |earlier| earlier + 1);
        self.queue.insert(at, (to, queued, exe_queued, caller));
    }

    /// `AddEventNow` (0x0064A630; the client master's 0x00649E40): the new event goes after every queued event of its
    /// time (the scan runs from the front and stops at the first strictly later, `CompareTimes` answering +1), so
    /// events due together come out oldest first, behind any `AddEventLater` event of that time.
    fn insert_now(&mut self, to: u32, queued: Queued, exe_queued: bool, caller: u32) {
        let at = self
            .queue
            .iter()
            .position(|(_, q, ..)| q.at.total_cmp(&queued.at).is_gt())
            .unwrap_or(self.queue.len());
        self.queue.insert(at, (to, queued, exe_queued, caller));
    }

    /// An event read back from a save, appended in file order (`AIMaster::Load` 0x0064AAD0 reads the list 0x40F6 element by
    /// element and `AIEventList::PushBack`s each, the CALL at 0x0064ABD9, with no time comparison): put at the queue's back
    /// whatever its time, so a file not in time order stays as it is, and the later inserts walk it as the exe's do.
    /// Its caller is the event's creator; [`World::load`] gives the record's own.
    pub fn queue_restored(&mut self, to: u32, queued: Queued) {
        let caller = queued.event.creator;
        self.push_restored(caller, to, queued);
    }

    /// [`Self::queue_restored`] with the record's caller (field 0x40F9, which `CAIEvent::ReadBaseFromSave` 0x0079BF60 reads
    /// into the node's +0xC for every id).
    fn push_restored(&mut self, caller: u32, to: u32, queued: Queued) {
        let exe_queued = queued.at > self.now;
        self.queue.push((to, queued, exe_queued, caller)); // AIEventList::PushBack, CALL 0x0064ABD9
    }

    /// `AIMaster::Load` (0x0064AAD0): a save's AI event list (field 0x40F6) read back element by element in file order,
    /// each record that `CAIEvent::ReadFromSave` (0x0079C0C0) keeps appended to the queue (`AIEventList::PushBack`, the call
    /// at 0x0064ABD9) with no time comparison, and each it does not deleted (slot 0 at 0x0064ABCD). Answers how many were
    /// kept.
    ///
    /// The record's id alone decides (the switch at 0x0079C0F0): one of [`SAVED_PLAIN_EVENTS`] is read as its five base
    /// fields, whatever else the record holds ([`World::restore_plain_event`]); one of [`SAVED_DATA_EVENTS`] with its script
    /// event too, which is always kept (`ReadBaseFromSave` 0x0079BF60 and `CScriptEvent::ReadFromSave` 0x0069CDC0 both
    /// answer true), a record without that struct reading the constructor's event (`CScriptEvent::CScriptEvent`
    /// 0x0069BAC0: type 0, no creator or target, no script); any other id is deleted. The due time is the record's day and
    /// milliseconds as written (`ReadBaseFromSave` reads them raw), one already past included, so it keeps its own moment
    /// and the next save writes it again ([`World::write_event_queue`]); the world timer is the save's already
    /// ([`World::set_clocks`]).
    ///
    /// An event that names no target of its own takes the object it is delivered to, which `CCObject::DeliverEventScript`
    /// (0x006985F0) gives it when it runs.
    ///
    /// The caller of a record (field 0x40F9, the node's +0xC, which `ReadBaseFromSave` reads for ids 10 and 0x18 as for
    /// the rest) is kept with its entry, apart from the event's creator, and the next save writes it back
    /// ([`World::write_event_queue`]).
    ///
    /// The list reader's null checks (0x0064AB5E, 0x0064AB84) and the failed allocation (0x0064AB9A) have no case here: the
    /// records come parsed. The exe answers a constant 1 (`MOV EAX, 0x1` at 0x0064ABEB), whatever it kept; this answers the
    /// count kept, for the load's log.
    pub fn load(&mut self, records: impl IntoIterator<Item = ReadEvent>) -> usize {
        let mut kept = 0;
        for record in records {
            let moment_ms = f64::from(record.day) * DAY_MS as f64 + f64::from(record.time);
            let at = (moment_ms - self.timer_offset_ms) / 1000.0;
            if SAVED_PLAIN_EVENTS.contains(&record.id) {
                kept += usize::from(self.restore_plain_event(record.id, record.caller, record.target, at));
                continue;
            }
            if !SAVED_DATA_EVENTS.contains(&record.id) {
                continue; // CAIEvent::ReadFromSave answers false: deleted at 0x0064ABCD
            }
            let ReadScriptEvent { mut event, script } = record.data.unwrap_or(ReadScriptEvent {
                event: crate::scripting::events::EventData::new(0),
                script: None,
            });
            if event.target == crate::scripting::value::OBJECT_INVALID {
                event.target = record.target;
            }
            let mut queued = Queued { at, event, script };
            if record.id == LOCATION_EVENT {
                queued.event.plain = Some(LOCATION_EVENT); // as `restore_location_event` marks it
            }
            self.push_restored(record.caller, record.target, queued);
            kept += 1;
        }
        kept
    }

    /// Whether an event of this kind waits in the queue (a load ends its game mode when its last event has run).
    pub fn has_queued(&self, kind: i32) -> bool {
        self.queue
            .iter()
            .any(|(_, q, ..)| q.event.plain.is_none() && q.event.kind == kind)
    }

    /// How many events wait.
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }

    /// The destroy events due by now, delivered ahead of the queue's other events, which are left: a test's shorthand for
    /// the drain where only the destroys are looked at. The drain itself takes each at its place
    /// ([`Self::next_due_event`]).
    #[cfg(test)]
    pub(crate) fn destroy_due(&mut self) {
        let now = self.now;
        let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.queue).into_iter().partition(|(to, q, ..)| {
            q.event.plain == Some(destroy::DESTROY_EVENT)
                && q.at <= now
                && self.get(*to).is_none_or(|o| o.kind != ObjectType::AreaOfEffect)
        });
        self.queue = kept;
        for (id, ..) in due {
            destroy::deliver(self, id);
        }
    }

    /// Takes the next event due by now that runs a script: the front of the time-ordered queue, where it is due
    /// ([`Self::is_front_event_due`]; see `insert_later` and `insert_now` for the order of events due together), the
    /// engine events before it delivered on the way, each at its place ([`Self::next_due_event`]). While the world is held
    /// only those delivered at once are (`held`).
    pub fn next_due(&mut self) -> Option<Queued> {
        self.next_due_to().map(|(_, q)| q)
    }

    /// The next event due, as `next_due`, with the object it is delivered to. An area of effect's destroy met on the way
    /// is delivered with no script runner, so the EXITs its removal raises are queued (a test, a host without scripts; the
    /// frame's drain delivers it with its runner, `events::dispatch`).
    pub fn next_due_to(&mut self) -> Option<(u32, Queued)> {
        loop {
            match self.next_due_event()? {
                Due::Handled => {}
                Due::AreaOfEffectDestroy(aoe) => {
                    crate::scripting::commands::Functions::new(self).area_of_effect_destroy_event(aoe);
                }
                Due::Script(to, queued) => return Some((to, *queued)),
            }
        }
    }

    /// One turn of the drain's loop in `AIMaster::UpdateState` (0x0064AE30): while an event is pending (`EventPending`
    /// 0x0064A850, [`Self::is_front_event_due`]) the front is popped (`PopEvent` 0x0064A8A0, the call at 0x0064AEC4) and
    /// delivered (`AIMaster::ProcessEvent` 0x0064A8C0, the call at 0x0064AED4), whatever its kind: a destroy (0xB) is an
    /// event at its place in the list as any other, so the events queued to an object ahead of its destroy reach it first,
    /// and each event taken is one the budget's test stood before. None when none is due.
    ///
    /// The engine events whose handler needs nothing of the caller are delivered here and answered as [`Due::Handled`]:
    /// the destroy of any object but an area of effect ([`destroy::deliver`]) and a creature's event 0x18
    /// ([`Self::handle_location_event`]). The rest are the caller's to deliver.
    pub fn next_due_event(&mut self) -> Option<Due> {
        crate::game::effects::projectiles::land_projectiles(self);
        self.stack_uses_due();
        let Some(at) = self.is_front_event_due() else {
            self.load_step_pause(None); // GameModeLoading::Update's AreaLoadSteps, CALL 0x006C9705
            return None;
        };
        let (to, queued, ..) = self.queue.remove(at);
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

    /// The next delivery at once still on the queue, for a frame that does not drain (the game paused, a mode that
    /// does not run the world): `AIMaster::DeliverNow` (0x0064AD80) calls `ProcessEvent` (0x0064A8C0) where it is
    /// called, whatever the pause and the mode, so an entry that stands for one (`exe_queued` false, see
    /// [`Self::push_queued`]) is handed on in such a frame too, in the queue's order. The exe's queued events are not
    /// looked at, nor the engine's own events (a destroy, event 0x18), nor a kind the world map's load step holds; the
    /// drain's own work (the projectiles, the stacked uses) is not done.
    pub(crate) fn take_delivery_at_once(&mut self) -> Option<(u32, Queued)> {
        let at = self.queue.iter().position(|(_, q, exe_queued, _)| {
            !*exe_queued && q.event.plain.is_none() && q.at <= self.now && !self.world_map_holds(q.event.kind)
        })?;
        let (to, queued, ..) = self.queue.remove(at);
        Some((to, queued))
    }

    /// `ClientAIMaster::IsFrontEventDue` (0x006499D0), the server's `AIMaster::EventPending` (0x0064A850) alike: the front
    /// event, where it is due by now (`CompareTimes` 0x00A35BE0 answering 0 or less, `SETLE` at 0x00649A0D), and none with
    /// the queue empty (0x006499D4). Only the front is looked at: a due event behind one not yet due waits for it, as in a
    /// queue a save left out of order ([`World::queue_restored`]). The front is the first event this drain hands on: while
    /// the world is held the delayed events wait; and the world map's load step holds its kinds.
    fn is_front_event_due(&self) -> Option<usize> {
        let front = self.queue.iter().position(|(_, q, exe_queued, _)| {
            !(self.held && *exe_queued) && !self.world_map_holds(q.event.kind) // load step 7, 0x006C91F2
        })?;
        (self.queue[front].1.at <= self.now).then_some(front)
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    use crate::gui::GameMode;
    use crate::world::state::tests_support::event;

    /// The kinds of the events due now, taken in order.
    fn due(w: &mut World) -> Vec<i32> {
        std::iter::from_fn(|| w.next_due_to())
            .map(|(_, q)| q.event.kind)
            .collect()
    }

    /// A paused game updates no creature, so a command queued in the pause is not begun: the save's own Wait is queued
    /// in the loading mode and begins when the game goes on.
    #[test]
    fn a_paused_game_updates_no_creature() {
        let mut w = World::default();
        assert!(!w.update_held(7));
        w.set_paused(true);
        assert!(w.update_held(7));
        w.set_paused(false);
        assert!(!w.update_held(7));
    }

    /// In a held world the delayed events (DelayEvent, SignalEvent without bProcessImmediate: AddEventDeltaTime) wait,
    /// even one due now, since only AIMaster::Update (0x0064AF00) delivers them; one delivered at once (DeliverNow,
    /// 0x0064AD80: GAMEMODE_CHANGE, an immediate SignalEvent) is. A delay queued in the cut is timed from the frozen
    /// time, so after the leave it falls due by its whole delay.
    #[test]
    fn a_cutscene_holds_the_delayed_events_and_delivers_the_immediate() {
        let mut w = World::default();
        w.tick(10.0);
        // Before the cut: one due at 11 s, one queued through AddEventDeltaTime for now.
        w.queue_to(7, event(1, 11.0));
        w.switch_mode_at_once(GameMode::Cutscene, true);
        w.queue_delayed(event(2, w.now));
        w.queue(event(3, w.now));
        let delay = w.now + 2.0;
        w.queue_delayed(event(4, delay));
        w.tick(20.0);
        assert_eq!(
            due(&mut w),
            [60, 3],
            "GAMEMODE_CHANGE and the immediate one, nothing exe_queued"
        );
        w.queue(event(5, w.now));
        assert_eq!(due(&mut w), [5], "an immediate one is delivered in the cut");
        // The leave: the frame after it the delayed events due by the world's time come in their order.
        w.switch_mode_at_once(GameMode::Explore, true);
        w.tick(20.5);
        assert_eq!(w.now, 10.5);
        let mut after = due(&mut w);
        after.sort_unstable();
        assert_eq!(
            after,
            [2, 60],
            "the one due at the frozen time, and the leave's GAMEMODE_CHANGE"
        );
        w.tick(21.0);
        assert_eq!(due(&mut w), [1], "the one due at 11 s");
        w.tick(21.9);
        assert!(
            due(&mut w).is_empty(),
            "the cut's 2 s delay counts from the frozen time"
        );
        w.tick(22.0);
        assert_eq!(due(&mut w), [4]);
    }

    /// A conversation (mode 4), where a line's cut plays, holds nothing (it never calls 0x005D5540): the clock goes
    /// on, delayed events come due and only its frozen participants are not updated.
    #[test]
    fn a_conversation_holds_nothing() {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "o", OBJECT_INVALID, Vec3::ZERO);
        w.tick(10.0);
        w.switch_mode_at_once(GameMode::Dialog, true);
        w.frozen.insert(c);
        assert!(!w.world_held());
        w.queue_delayed(event(2, w.now + 1.0));
        w.tick(11.0);
        assert_eq!(w.now, 11.0);
        assert_eq!(due(&mut w), [60, 2]);
        assert!(w.update_held(c) && !w.update_held(other), "only the participants stand");
        // A cut (after the conversation: one asked in it waits for its end): every creature stands; after it, the frozen
        // set alone again.
        w.frozen.clear();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Cutscene, true);
        assert!(w.update_held(c) && w.update_held(other));
        w.switch_mode_at_once(GameMode::Explore, true);
        assert!(!w.update_held(c) && !w.update_held(other));
    }

    /// Events due together: `AddEventLater` (0x0064A740) puts the new one before those of its time, `AddEventNow`
    /// (0x0064A630) after them (DAOLib dev/LOAD_EVENTS.md, #357).
    #[test]
    fn events_due_together_come_out_in_the_engines_order() {
        let mut w = World {
            now: 10.0,
            ..World::default()
        };
        // Later: newest first.
        w.queue_delayed(event(1, 12.0));
        w.queue_delayed(event(2, 12.0));
        w.queue_delayed(event(3, 11.0));
        w.now = 12.0;
        assert_eq!(due(&mut w), [3, 2, 1]);
        // Now: oldest first.
        w.queue_delayed(event(4, w.now));
        w.queue_delayed(event(5, w.now));
        assert_eq!(due(&mut w), [4, 5]);
        // Mixed: the Later ones newest first, then the Now ones oldest first, however they were queued.
        w.now = 20.0;
        w.queue_delayed(event(10, 20.0));
        w.queue_delayed(event(11, 22.0));
        w.queue_delayed(event(12, 22.0));
        w.queue_delayed(event(13, 20.0));
        w.now = 22.0;
        assert_eq!(due(&mut w), [10, 13, 12, 11]);
        w.now = 30.0;
        w.queue_delayed(event(20, 31.0));
        w.queue_delayed(event(21, 31.0));
        w.queue_delayed(event(22, 30.0));
        w.now = 31.0;
        assert_eq!(due(&mut w), [22, 21, 20]);
        // A Now event due at a later time (the world's clock got there) goes behind a Later one queued before.
        w.queue_delayed(event(30, 33.0));
        w.now = 33.0;
        w.queue_delayed(event(31, 33.0));
        w.queue_delayed(event(32, 34.0));
        w.queue_delayed(event(33, 33.0));
        assert_eq!(due(&mut w), [30, 31, 33]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::state::tests_support::due;
    use crate::world::state::tests_support::kinds;
    use crate::world::state::timer::DAY_SECONDS;

    /// `WorldTimer::AddTime` (0x00A35B90) answers -2 for milliseconds not below the day (`CMP EAX,ECX / JGE` at 0x00A35BA2,
    /// a signed compare with +0x4C), and `AddEventDeltaTime` then answers 0 with nothing queued (0x0064AD32). One below the
    /// day, and a negative count, pass.
    #[test]
    fn add_event_delta_time_0x0064ace0_refuses_a_day_of_milliseconds() {
        let mut w = World::default();
        let to = w.hero();
        assert!(!w.add_event_delta_time(to, 0, DAY_MS as i32, EventData::new(1), None));
        assert!(!w.add_event_delta_time(to, 3, DAY_MS as i32 + 1, EventData::new(2), None));
        assert_eq!(w.queue_len(), 0, "a refused event is not queued");
        assert!(w.add_event_delta_time(to, 0, DAY_MS as i32 - 1, EventData::new(3), None));
        assert!(w.add_event_delta_time(to, 0, -1, EventData::new(4), None));
        assert_eq!(w.queue_len(), 2);
    }

    /// The event is due the days and milliseconds after the world's time (`WorldTime` 0x00A35AF0, then AddTime's sum,
    /// 0x00A35BAD..0x00A35BB9, carrying a day where the milliseconds reach one).
    #[test]
    fn add_event_delta_time_0x0064ace0_is_due_the_delay_after_now() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 10.0;
        w.add_event_delta_time(to, 1, 500, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 0, -500, EventData::new(3), None);
        assert_eq!(due(&w, 1), 10.0 + f64::from(DAY_SECONDS) + 0.5);
        assert_eq!(due(&w, 2), 10.0);
        assert_eq!(due(&w, 3), 9.5);
    }

    /// A count of 0 (`TEST EDI,EDI / JBE` at 0x0064AD56) goes through `AddEventNow` (0x0064A630) whatever the days: behind
    /// every event of its time, so events due together come out in the order queued.
    #[test]
    fn add_event_delta_time_0x0064ace0_puts_no_milliseconds_behind_its_time() {
        let mut w = World::default();
        let to = w.hero();
        w.add_event_delta_time(to, 1, 0, EventData::new(1), None);
        w.add_event_delta_time(to, 1, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 1, 0, EventData::new(3), None);
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        w.add_event_delta_time(to, 0, 0, EventData::new(5), None);
        assert_eq!(kinds(&w), [4, 5, 1, 2, 3]);
    }

    /// Any other count, a negative one included (JBE jumps on zero alone after TEST), goes through `AddEventLater`
    /// (0x0064A740): in front of every event of its time, so events due together come out newest first.
    #[test]
    fn add_event_delta_time_0x0064ace0_puts_other_milliseconds_before_its_time() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 500, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 500, EventData::new(2), None);
        w.add_event_delta_time(to, 0, -100, EventData::new(3), None);
        w.add_event_delta_time(to, 0, -100, EventData::new(4), None);
        assert_eq!(kinds(&w), [4, 3, 2, 1]);
    }

    /// The two ends meet: an event queued with milliseconds goes in front of one queued with none for the same time, and
    /// one queued with none goes behind both (0x0064AD58 AddEventLater, 0x0064AD65 AddEventNow).
    #[test]
    fn add_event_delta_time_0x0064ace0_orders_both_ends_of_one_time() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        w.now = 0.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(2), None);
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(3), None);
        assert_eq!(kinds(&w), [2, 1, 3]);
    }

    /// The event is queued as given (AddEventLater writes the addressee, creator, kind and data to node +0xC..+0x18) and is
    /// delivered to the object it was queued to, whatever its target field, once due and not before.
    #[test]
    fn add_event_delta_time_0x0064ace0_delivers_the_event_as_given_to_its_object() {
        let mut w = World::default();
        let to = w.hero();
        let mut e = EventData::new(1001);
        e.creator = 7;
        e.target = 8;
        e.ints = vec![1, 2];
        assert!(w.add_event_delta_time(to, 0, 2000, e, Some("s".into())));
        assert!(w.next_due_to().is_none(), "not due yet");
        w.now = 2.0;
        let (at, q) = w.next_due_to().expect("due");
        assert_eq!(at, to);
        assert_eq!((q.event.kind, q.event.creator, q.event.target), (1001, 7, 8));
        assert_eq!(q.event.ints, [1, 2]);
        assert_eq!(q.script.as_deref(), Some("s"));
    }

    /// An event queued through AddEventDeltaTime, one due now included, is delivered only by `AIMaster::Update` (0x0064AF00),
    /// so it waits while the world is held and comes once it is let go.
    #[test]
    fn add_event_delta_time_0x0064ace0_waits_while_the_world_is_held() {
        let mut w = World::default();
        let to = w.hero();
        w.set_held(true);
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        assert!(w.next_due_to().is_none());
        w.set_held(false);
        assert_eq!(w.next_due_to().map(|(_, q)| q.event.kind), Some(1));
    }

    /// An accepted event answers 1 (AddEventLater and AddEventNow return 1, passed back at 0x0064AD58/0x0064AD65).
    #[test]
    fn add_event_delta_time_0x0064ace0_answers_true_when_queued() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(1), None));
        assert!(w.add_event_delta_time(to, 2, 10, EventData::new(2), None));
    }

    /// `ClientAIMaster::AddEventDeltaTime` (0x0064A230) has the AI master's rule, run on the one queue: a failed
    /// `AddTime` (milliseconds not below a day, -2) is tested at 0x0064A280 and answers 0 with nothing queued
    /// (0x0064A2C3), whatever the days, while the queue already there stays as it was.
    #[test]
    fn client_add_event_delta_time_0x0064a230_refuses_milliseconds_not_below_a_day() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 100, EventData::new(1), None));
        assert!(!w.add_event_delta_time(to, 0, DAY_MS as i32, EventData::new(2), None));
        assert!(!w.add_event_delta_time(to, 2, DAY_MS as i32 + 5, EventData::new(3), None));
        assert!(!w.add_event_delta_time(to, -1, i32::MAX, EventData::new(4), None));
        assert_eq!(kinds(&w), [1]);
    }

    /// No milliseconds (`TEST EDI,EDI / JBE` at 0x0064A284/0x0064A2A6) go through `AddEventNow` (0x00649E40, CALL at
    /// 0x0064A2B5) whatever the days: behind each event already due at the same time, those queued with milliseconds
    /// included.
    #[test]
    fn client_add_event_delta_time_0x0064a230_no_milliseconds_go_behind_their_time() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        w.now = day - 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        w.now = 0.0;
        w.add_event_delta_time(to, 1, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 1, 0, EventData::new(3), None);
        assert_eq!(kinds(&w), [1, 2, 3]);
        assert_eq!(due(&w, 2), day);
    }

    /// Any other count, a negative one included (JBE after TEST takes zero alone), goes through `AddEventLater`
    /// (0x00649FA0, CALL at 0x0064A2A8): in front of each event already due at the same time.
    #[test]
    fn client_add_event_delta_time_0x0064a230_other_milliseconds_go_before_their_time() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 3.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(2), None);
        w.now = 4.0;
        w.add_event_delta_time(to, 0, -1000, EventData::new(3), None);
        assert_eq!(kinds(&w), [3, 2, 1]);
        assert_eq!(due(&w, 3), 3.0);
    }

    /// The event is due the world's time (`WorldTime` 0x00A35AF0, CALL at 0x0064A24D) plus the days and milliseconds, as
    /// `AddTime` (0x00A35B90, CALL at 0x0064A27B) sums them, carrying a day where the time of day reaches one.
    #[test]
    fn client_add_event_delta_time_0x0064a230_is_due_the_delay_after_now() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, DAY_MS as i32 - 200, 0.0);
        w.add_event_delta_time(to, 2, 700, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 100, EventData::new(2), None);
        assert_eq!(w.timer_after(due(&w, 1) - w.now), (6, 500));
        assert_eq!(w.timer_after(due(&w, 2) - w.now), (3, DAY_MS as i32 - 100));
        assert_eq!(due(&w, 1), w.now + (2 * DAY_MS + 700) as f64 / 1000.0);
    }

    /// `AIMaster::AddEventNow` (0x0064A630) walks the list from the front (`GetFrontNode` 0x00A3BB80, `StepForward`
    /// 0x00A3BB90) and puts the new event before the first node `CompareTimes` (0x00A35BE0) finds strictly later (answer 1
    /// at 0x0064A6EC, `InsertBefore` at 0x0064A6F9): in a list a save left out of order, the first later one from the
    /// front, with an earlier one behind it passed by.
    #[test]
    fn add_event_now_0x0064a630_goes_before_the_first_later_node_from_the_front() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 2.0));
        w.queue_restored(to, restored(2, 6.0));
        w.queue_restored(to, restored(3, 1.0));
        w.queue_restored(to, restored(4, 8.0));
        w.now = 4.0;
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(5), None));
        assert_eq!(kinds(&w), [1, 5, 2, 3, 4]);
    }

    /// A node due at the new event's time is not later (`CompareTimes` answers 0, `JNZ` 0x0064A6F1 to the step at
    /// 0x0064A70A): the walk goes on past every one due with it, an `AddEventLater` one included, so events due together
    /// come out oldest first.
    #[test]
    fn add_event_now_0x0064a630_goes_behind_the_events_due_with_it() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        w.now = 1.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(3), None);
        w.now = 3.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(5), None);
        assert_eq!(kinds(&w), [3, 1, 2, 5, 4]);
    }

    /// With no node later, an empty list (`JZ` at 0x0064A6C0) or a walk to the end with none found (0x0064A717), the new
    /// event is appended (`PushBack` 0x0064A590 at 0x0064A71E), behind earlier ones out of order too.
    #[test]
    fn add_event_now_0x0064a630_appends_where_no_node_is_later() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 7.0;
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(1), None));
        assert_eq!(kinds(&w), [1]);
        w.queue_restored(to, restored(2, 6.0));
        w.queue_restored(to, restored(3, 2.0));
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(4), None));
        assert_eq!(kinds(&w), [1, 2, 3, 4]);
    }

    /// The node holds the event as given (due time +4/+8, creator +0xC, target +0x10, kind +0x14, data +0x18, written at
    /// 0x0064A68E..0x0064A6B2) and the call answers 1 (0x0064A723), passed back by `AddEventDeltaTime` as true.
    #[test]
    fn add_event_now_0x0064a630_queues_the_event_as_given_and_answers_1() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 3.0;
        let mut e = EventData::new(1002);
        e.creator = 5;
        e.target = 6;
        e.ints = vec![9];
        assert!(w.add_event_delta_time(to, 0, 0, e, Some("t".into())));
        let pending = w.pending_events();
        let (at, q) = pending[0];
        assert_eq!(at, to);
        assert_eq!(q.at, 3.0);
        assert_eq!((q.event.kind, q.event.creator, q.event.target), (1002, 5, 6));
        assert_eq!(q.event.ints, [9]);
        assert_eq!(q.script.as_deref(), Some("t"));
    }

    /// `AIMaster::AddEventLater` (0x0064A740) walks the list from the back (`GetBackNode` 0x0064A600, `StepBack`
    /// 0x0064A5F0) and puts the new event right after the first node `CompareTimes` (0x00A35BE0) finds strictly earlier
    /// (answer -1 at 0x0064A7FC, `InsertAfter` at 0x0064A809): in a list a save left out of order, the first earlier one
    /// from the back, with a later one before it passed by.
    #[test]
    fn add_event_later_0x0064a740_goes_after_the_first_earlier_node_from_the_back() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 7.0));
        w.queue_restored(to, restored(2, 1.0));
        w.queue_restored(to, restored(3, 6.0));
        w.queue_restored(to, restored(4, 9.0));
        w.now = 3.0;
        assert!(w.add_event_delta_time(to, 0, 1000, EventData::new(5), None));
        assert_eq!(kinds(&w), [1, 2, 5, 3, 4]);
    }

    /// A node due at the new event's time is not earlier (`CompareTimes` answers 0, `JNZ` 0x0064A801 to the step at
    /// 0x0064A81A): the walk goes on past every one due with it, an `AddEventNow` one included, so events due together
    /// come out newest first, behind the earlier ones.
    #[test]
    fn add_event_later_0x0064a740_goes_in_front_of_the_events_due_with_it() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(3), None);
        w.add_event_delta_time(to, 0, 1000, EventData::new(4), None);
        w.now = 3.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(5), None);
        assert_eq!(kinds(&w), [1, 4, 3, 2, 5]);
    }

    /// With no node earlier, an empty list (`JZ` at 0x0064A7D0) or a walk to the front with none found (0x0064A827), the
    /// new event goes at the front (`PushFront` 0x0064A580 at 0x0064A82E), before later ones out of order too.
    #[test]
    fn add_event_later_0x0064a740_goes_to_the_front_where_no_node_is_earlier() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 500, EventData::new(1), None));
        assert_eq!(kinds(&w), [1]);
        w.queue_restored(to, restored(2, 4.0));
        w.queue_restored(to, restored(3, 8.0));
        assert!(w.add_event_delta_time(to, 0, 200, EventData::new(4), None));
        assert_eq!(kinds(&w), [4, 1, 2, 3]);
    }

    /// The node holds the event as given (due time +4/+8, creator +0xC, target +0x10, kind +0x14, data +0x18, written at
    /// 0x0064A79E..0x0064A7C2) and the call answers 1 (0x0064A833), passed back by `AddEventDeltaTime` as true.
    #[test]
    fn add_event_later_0x0064a740_queues_the_event_as_given_and_answers_1() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 3.0;
        let mut e = EventData::new(1003);
        e.creator = 11;
        e.target = 12;
        e.ints = vec![4, 5];
        assert!(w.add_event_delta_time(to, 0, 2000, e, Some("u".into())));
        let pending = w.pending_events();
        let (at, q) = pending[0];
        assert_eq!(at, to);
        assert_eq!(q.at, 5.0);
        assert_eq!((q.event.kind, q.event.creator, q.event.target), (1003, 11, 12));
        assert_eq!(q.event.ints, [4, 5]);
        assert_eq!(q.script.as_deref(), Some("u"));
    }

    /// A save's script-event record (id 24) queued to `to` due `at`, with an int of data.
    fn location_event(w: &mut World, to: u32, at: f64) {
        let mut event = EventData::new(1004);
        event.ints = vec![3];
        w.restore_location_event(
            to,
            Queued {
                at,
                event,
                script: None,
            },
        );
    }

    /// `AIMaster::WriteEventQueue` (0x0064A9D0) writes every queued event, whatever its id, one record each (the list
    /// resized to `GetCount`, 0x0064AA11, and the loop to the last node, 0x0064AAB5): a script's, a plain one of a kept
    /// id, a 24 and a pending destroy all at once; an empty queue writes none (0x0064AA2D).
    #[test]
    fn write_event_queue_0x0064a9d0_writes_every_event_whatever_its_id() {
        let mut w = World::default();
        assert!(w.write_event_queue().is_empty());
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(1001), None));
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[0], to, to, 1.0));
        location_event(&mut w, to, 2.0);
        assert!(w.restore_plain_event(destroy::DESTROY_EVENT, to, to, 3.0));
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[0], to, to, 4.0));
        let mut ids: Vec<i32> = w.write_event_queue().iter().map(|e| e.id).collect();
        assert_eq!(ids.len(), 5, "one record an event, two of one id included");
        ids.sort_unstable();
        let mut all = [
            SCRIPT_EVENT,
            SAVED_PLAIN_EVENTS[0],
            LOCATION_EVENT,
            destroy::DESTROY_EVENT,
            SAVED_PLAIN_EVENTS[0],
        ];
        all.sort_unstable();
        assert_eq!(ids, all);
    }

    /// The records are in the list's order from the front (`GetFrontNode` 0x00A3BB80 at 0x0064AA22, `StepForward`
    /// 0x00A3BB90 at 0x0064AAA7): a queue read back out of time order is written as it stands, not sorted, and an event
    /// queued since sits where the queue put it.
    #[test]
    fn write_event_queue_0x0064a9d0_writes_in_the_lists_order_from_the_front() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[0], to, to, 9.0));
        location_event(&mut w, to, 4.0);
        assert!(w.restore_plain_event(destroy::DESTROY_EVENT, to, to, 1.0));
        assert!(w.add_event_delta_time(to, 0, 500, EventData::new(1001), None));
        let ids: Vec<i32> = w.write_event_queue().iter().map(|e| e.id).collect();
        assert_eq!(
            ids,
            [
                SCRIPT_EVENT,
                SAVED_PLAIN_EVENTS[0],
                LOCATION_EVENT,
                destroy::DESTROY_EVENT
            ]
        );
    }

    /// Each record's template is the event's id's (`CAIEvent::GetSaveStructType` 0x0079BDF0, CALL at 0x0064AA5F): the script
    /// one for id 10 alone, the base one for every other, 24 with its data included.
    #[test]
    fn write_event_queue_0x0064a9d0_takes_the_script_template_for_id_10_alone() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 0, EventData::new(1001), None));
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[1], to, to, 2.0));
        location_event(&mut w, to, 3.0);
        let written: Vec<(i32, bool)> = w
            .write_event_queue()
            .iter()
            .map(|e| (e.id, e.script_template))
            .collect();
        assert_eq!(
            written,
            [
                (SCRIPT_EVENT, true),
                (SAVED_PLAIN_EVENTS[1], false),
                (LOCATION_EVENT, false)
            ]
        );
    }

    /// Each record holds the node's due day and milliseconds as they stand (`WriteBaseToSave` 0x0079BE40, fields 0x40F7 and
    /// 0x40F8): one already due and not delivered keeps its past time, one days on its day.
    #[test]
    fn write_event_queue_0x0064a9d0_writes_the_due_time_as_it_stands() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, 1000, 0.0);
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[0], to, to, w.now - 0.5));
        assert!(w.add_event_delta_time(to, 2, 250, EventData::new(1001), None));
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(3, 500), (5, 1250)]);
    }

    /// A save's record as `CAIEvent::ReadFromSave` (0x0079C0C0) reads it, for `World::load`'s tests.
    fn read_event(day: i32, time: i32, caller: u32, target: u32, id: i32, data: Option<ReadScriptEvent>) -> ReadEvent {
        ReadEvent {
            day,
            time,
            caller,
            target,
            id,
            data,
        }
    }

    /// A script event's struct (field 0x410A): type 81 from 7 to 9, its script and a float.
    fn script_struct() -> ReadScriptEvent {
        let mut event = EventData::new(81);
        event.creator = 7;
        event.target = 9;
        event.floats = vec![1.5];
        ReadScriptEvent {
            event,
            script: Some("gen00pt_test".into()),
        }
    }

    /// `AIMaster::Load` (0x0064AAD0) reads the list element by element in file order and `PushBack`s each event it keeps
    /// (0x0064ABD9): a file out of time order stays as it is, behind whatever the queue already held, earlier or not.
    #[test]
    fn load_0x0064aad0_appends_each_record_in_file_order() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, 1000, 0.0);
        assert!(w.add_event_delta_time(to, 0, 20_000, EventData::new(1001), None));
        let id = SAVED_PLAIN_EVENTS[0];
        let kept = w.load([
            read_event(3, 9000, to, to, id, None),
            read_event(3, 2000, to, to, id, None),
            read_event(3, 5000, to, to, id, None),
        ]);
        assert_eq!(kept, 3);
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(3, 21_000), (3, 9000), (3, 2000), (3, 5000)]);
    }

    /// A plain id (`ReadFromSave`'s cases 6, 7, 0xB, 0xC, 0xD, 0x10 and 0x1B at 0x0079C0F0) is read as its five base fields
    /// (`ReadBaseFromSave` 0x0079BF60) whatever else the record holds: the next save writes it back with its caller, its
    /// object and its id, as a base record without data.
    #[test]
    fn load_0x0064aad0_keeps_a_plain_id_as_its_five_fields() {
        for id in SAVED_PLAIN_EVENTS {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(
                w.load([read_event(3, 4000, 5, 6, id, Some(script_struct()))]),
                1,
                "id {id}"
            );
            let written = w.write_event_queue();
            assert_eq!(written.len(), 1);
            let e = written[0];
            assert_eq!((e.day, e.time, e.caller, e.target, e.id), (3, 4000, 5, 6, id));
            assert!(!e.script_template);
            assert!(e.data.is_none(), "id {id}: no data kept");
            let pending = w.pending_events();
            assert_eq!(pending[0].0, 6);
            assert_eq!(pending[0].1.event.plain, Some(id));
            assert!(pending[0].1.script.is_none());
        }
    }

    /// Ids 10 and 0x18 are read with their script event (`ReadFromSaveWithData` 0x0079C000, field 0x410A): its type,
    /// creator, target, script and data, delivered to the record's object. 10 is a script event; 0x18 the creature
    /// handler's own, written back with its data.
    #[test]
    fn load_0x0064aad0_keeps_ids_10_and_24_with_their_script_event() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let kept = w.load([
            read_event(3, 2000, 7, 4, SCRIPT_EVENT, Some(script_struct())),
            read_event(3, 3000, 7, 4, LOCATION_EVENT, Some(script_struct())),
        ]);
        assert_eq!(kept, 2);
        let pending = w.pending_events();
        assert_eq!(pending.len(), 2);
        for (i, plain) in [(0, None), (1, Some(LOCATION_EVENT))] {
            let (to, q) = pending[i];
            assert_eq!(to, 4);
            assert_eq!(q.event.plain, plain);
            assert_eq!((q.event.kind, q.event.creator, q.event.target), (81, 7, 9));
            assert_eq!(q.event.floats, vec![1.5]);
            assert_eq!(q.script.as_deref(), Some("gen00pt_test"));
        }
        let written: Vec<(i32, bool, bool)> = w
            .write_event_queue()
            .iter()
            .map(|e| (e.id, e.script_template, e.data.is_some()))
            .collect();
        assert_eq!(written, [(SCRIPT_EVENT, true, true), (LOCATION_EVENT, false, true)]);
    }

    /// Ids 10 and 0x18 are kept even without a script struct: `ReadBaseFromSave` and `CScriptEvent::ReadFromSave`
    /// (0x0069CDC0) both answer true, so the event is the constructor's (`CScriptEvent::CScriptEvent` 0x0069BAC0): type 0, no
    /// creator, no script, no data, for the record's object.
    #[test]
    fn load_0x0064aad0_keeps_ids_10_and_24_without_a_struct_as_the_constructors_event() {
        for id in SAVED_DATA_EVENTS {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(w.load([read_event(3, 2000, 7, 4, id, None)]), 1, "id {id}");
            let pending = w.pending_events();
            let (to, q) = pending[0];
            assert_eq!(to, 4);
            assert_eq!(q.event.kind, 0);
            assert_eq!(q.event.creator, crate::scripting::value::OBJECT_INVALID);
            assert!(q.event.ints.is_empty() && q.event.floats.is_empty() && q.event.objects.is_empty());
            assert!(q.script.is_none());
            assert_eq!(w.write_event_queue()[0].id, id);
        }
    }

    /// `CAIEvent::ReadFromSaveWithData` (0x0079C000) answers `ReadBaseFromSave` AND `CScriptEvent::ReadFromSave`
    /// (`AND EDI, EAX` at 0x0079C07F), both of which always answer true (0x0079BFE8, 0x0069CF6B): every record of id 10 or
    /// 0x18 is kept with its event, whatever its fields, with or without its struct.
    #[test]
    fn read_from_save_with_data_0x0079c000_always_keeps_the_record() {
        let invalid = crate::scripting::value::OBJECT_INVALID;
        for id in SAVED_DATA_EVENTS {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            let kept = w.load([
                read_event(0, 0, invalid, invalid, id, Some(script_struct())),
                read_event(-1, -5, 0, 0, id, None),
                read_event(3, 2000, 7, 4, id, Some(script_struct())),
            ]);
            assert_eq!(kept, 3, "id {id}");
            assert_eq!(w.queue_len(), 3);
            assert!(w.write_event_queue().iter().all(|e| e.id == id && e.data.is_some()));
        }
    }

    /// `CAIEvent::ReadFromSaveWithData` (0x0079C000) reads the base fields first (`ReadBaseFromSave` 0x0079BF60, CALL at
    /// 0x0079C02E): the event with its data is queued for the record's object at the record's due day and milliseconds,
    /// and the next save writes both back as read, beside the event's own data.
    #[test]
    fn read_from_save_with_data_0x0079c000_queues_the_event_for_the_records_object_at_its_time() {
        for id in SAVED_DATA_EVENTS {
            let mut w = World {
                now: 10.0,
                ..World::default()
            };
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(w.load([read_event(3, 2500, 7, 42, id, Some(script_struct()))]), 1);
            let pending = w.pending_events();
            let (to, q) = pending[0];
            assert_eq!(to, 42, "id {id}");
            assert_eq!(q.at, 11.5);
            assert_eq!(q.event.kind, 81);
            let written = w.write_event_queue();
            assert_eq!((written[0].day, written[0].time, written[0].target), (3, 2500, 42));
            assert!(written[0].data.is_some());
        }
    }

    /// `CAIEvent::ReadFromSave` (0x0079C0C0) answers false for every id outside its switch's cases (the bounds check at
    /// 0x0079C0E4 and the table's default both reach 0x0079C112 with ESI = 0): the ids between the cases, those below 6
    /// (0, a missing 0x40FB field's default at 0x0079C0D8, included) and those above 0x1B are deleted, with or without a
    /// struct.
    #[test]
    fn read_from_save_0x0079c0c0_deletes_every_id_outside_its_cases() {
        let ids = (-3..=0x30).chain([i32::MIN, i32::MAX]);
        for id in ids.filter(|id| !SAVED_PLAIN_EVENTS.contains(id) && !SAVED_DATA_EVENTS.contains(id)) {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            let kept = w.load([
                read_event(3, 2000, 1, 2, id, None),
                read_event(3, 2000, 1, 2, id, Some(script_struct())),
            ]);
            assert_eq!(kept, 0, "id {id}");
            assert_eq!(w.queue_len(), 0, "id {id}");
            assert!(w.write_event_queue().is_empty());
        }
    }

    /// `CAIEvent::ReadFromSave` (0x0079C0C0) reads a record by its id alone: a plain id goes to `ReadBaseFromSave`
    /// (0x0079C0FA), which ignores the struct the record holds, so it is kept with no data; a data id goes to
    /// `ReadFromSaveWithData` (0x0079C10B), which reads the struct field, there or not, so it is kept with its event.
    #[test]
    fn read_from_save_0x0079c0c0_the_id_alone_decides_how_a_record_is_read() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let plain = SAVED_PLAIN_EVENTS[0];
        let kept = w.load([
            read_event(3, 2000, 1, 2, plain, Some(script_struct())),
            read_event(3, 2000, 1, 2, SCRIPT_EVENT, None),
            read_event(3, 2000, 1, 2, LOCATION_EVENT, Some(script_struct())),
        ]);
        assert_eq!(kept, 3);
        let written: Vec<(i32, bool)> = w.write_event_queue().iter().map(|e| (e.id, e.data.is_some())).collect();
        assert_eq!(written, [(plain, false), (SCRIPT_EVENT, true), (LOCATION_EVENT, true)]);
        let pending = w.pending_events();
        assert_eq!(pending[0].1.event.plain, Some(plain));
        assert!(pending[0].1.script.is_none() && pending[0].1.event.floats.is_empty());
        assert_eq!(pending[1].1.event.kind, 0);
        assert_eq!(pending[2].1.event.kind, 81);
    }

    /// Any other id is deleted (`ReadFromSave` answers false; slot 0 called at 0x0064ABCD): not queued, so the next save
    /// does not write it, and the records after it are still read.
    #[test]
    fn load_0x0064aad0_deletes_any_other_id_and_reads_on() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let kept = w.load([
            read_event(3, 2000, 1, 2, 99, Some(script_struct())),
            read_event(3, 2000, 1, 2, 0, None),
            read_event(3, 3000, 1, 2, SAVED_PLAIN_EVENTS[1], None),
            read_event(3, 4000, 1, 2, 1, None),
            read_event(3, 5000, 1, 2, SCRIPT_EVENT, Some(script_struct())),
        ]);
        assert_eq!(kept, 2);
        let ids: Vec<i32> = w.write_event_queue().iter().map(|e| e.id).collect();
        assert_eq!(ids, [SAVED_PLAIN_EVENTS[1], SCRIPT_EVENT]);
    }

    /// The due day and milliseconds are read raw (`ReadBaseFromSave` 0x0079BF60, fields 0x40F7 and 0x40F8) against the
    /// world timer the load set: one already past when saved keeps its own moment, not the load's, and the next save
    /// writes it as read; one days on is due that far on.
    #[test]
    fn load_0x0064aad0_keeps_each_due_time_as_read_a_past_one_included() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 50.0;
        w.set_clocks(3, 1000, 0.0);
        let id = SAVED_PLAIN_EVENTS[0];
        w.load([
            read_event(3, 500, to, to, id, None),
            read_event(2, 0, to, to, id, None),
            read_event(5, 1250, to, to, id, None),
        ]);
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(3, 500), (2, 0), (5, 1250)]);
        let at: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at).collect();
        assert_eq!(at[0], 49.5);
        assert!(at[1] < at[0], "a day earlier");
        assert!((at[2] - (50.0 + (2 * DAY_MS + 250) as f64 / 1000.0)).abs() < 1e-6);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) reads the day (0x40F7) and milliseconds (0x40F8) raw: a record due before
    /// the load's timer keeps its own moment, and the next save writes both back as read.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_day_and_milliseconds_raw() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 100.0;
        w.set_clocks(4, 3000, 0.0);
        let id = SAVED_PLAIN_EVENTS[1];
        assert_eq!(
            w.load([
                read_event(1, 7, to, to, id, None),
                read_event(4, 2500, to, to, id, None)
            ]),
            2
        );
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(1, 7), (4, 2500)]);
        let at: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at).collect();
        assert_eq!(at[1], 99.5);
        assert!((at[0] - (100.0 - (3 * DAY_MS + 2993) as f64 / 1000.0)).abs() < 1e-6);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) keeps the caller (0x40F9, +0xC) as read: the next save writes it back.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_caller() {
        for id in SAVED_PLAIN_EVENTS {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(w.load([read_event(3, 2000, 41, 42, id, None)]), 1);
            assert_eq!(w.write_event_queue()[0].caller, 41, "id {id}");
            assert_eq!(w.pending_events()[0].1.event.creator, 41);
        }
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) keeps the target (0x40FA, +0x10) as read: the event is queued for that
    /// object, whether a plain record or one with its script event, and the next save writes it back.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_target() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let kept = w.load([
            read_event(3, 2000, 41, 42, SAVED_PLAIN_EVENTS[0], None),
            read_event(3, 3000, 41, 43, SCRIPT_EVENT, Some(script_struct())),
        ]);
        assert_eq!(kept, 2);
        let to: Vec<u32> = w.pending_events().iter().map(|(to, _)| *to).collect();
        assert_eq!(to, [42, 43]);
        let written: Vec<u32> = w.write_event_queue().iter().map(|e| e.target).collect();
        assert_eq!(written, [42, 43]);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) keeps the id (0x40FB, +0x14) as read: the next save writes each kept id
    /// back unchanged.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_id() {
        let mut w = World::default();
        w.set_clocks(3, 1000, 0.0);
        let ids: Vec<i32> = SAVED_PLAIN_EVENTS
            .iter()
            .chain(SAVED_DATA_EVENTS.iter())
            .copied()
            .collect();
        let records: Vec<ReadEvent> = ids.iter().map(|&id| read_event(3, 2000, 1, 2, id, None)).collect();
        assert_eq!(w.load(records), ids.len());
        let written: Vec<i32> = w.write_event_queue().iter().map(|e| e.id).collect();
        assert_eq!(written, ids);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) always answers true (`MOV EAX, 0x1` at 0x0079BFE8): every record
    /// `ReadFromSave` sends to it is kept, whatever its day, time, caller or target, an invalid object included.
    #[test]
    fn read_base_from_save_0x0079bf60_always_keeps_the_record() {
        let invalid = crate::scripting::value::OBJECT_INVALID;
        for id in SAVED_PLAIN_EVENTS.iter().chain(SAVED_DATA_EVENTS.iter()).copied() {
            let mut w = World::default();
            w.set_clocks(3, 1000, 0.0);
            assert_eq!(
                w.load([
                    read_event(0, 0, invalid, invalid, id, None),
                    read_event(-1, -5, 0, 0, id, None)
                ]),
                2,
                "id {id}"
            );
            assert_eq!(w.queue_len(), 2);
        }
    }

    /// The load reads an empty list without failing (0x0064AB35 skips the loop, and it returns true at 0x0064ABEB): nothing
    /// is queued and what the queue held stays.
    #[test]
    fn load_0x0064aad0_reads_an_empty_list_and_answers_the_kept_count() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.add_event_delta_time(to, 0, 500, EventData::new(1001), None));
        assert_eq!(w.load(Vec::<ReadEvent>::new()), 0);
        assert_eq!(w.queue_len(), 1);
        assert_eq!(w.load([read_event(0, 0, to, to, 99, None)]), 0);
        assert_eq!(w.queue_len(), 1);
    }

    /// `CAIEvent::ReadBaseFromSave` (0x0079BF60) reads the caller (field 0x40F9) into the node's +0xC for every id it reads,
    /// the script events' with the rest (`ReadFromSaveWithData` 0x0079C000 calls it first), and `WriteBaseToSave`
    /// (0x0079BE40) writes +0xC back: a script event read with a caller that is not its creator is written with that caller.
    #[test]
    fn read_base_from_save_0x0079bf60_keeps_the_caller_of_a_script_event() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, 0, 0.0);
        let record = script_struct();
        let creator = record.event.creator;
        let caller = creator + 34;
        assert_eq!(w.load([read_event(3, 9000, caller, to, SCRIPT_EVENT, Some(record))]), 1);
        let written = w.write_event_queue();
        assert_eq!(written[0].caller, caller, "the caller read, not the creator");
        assert_eq!(written[0].data.unwrap().event.creator, creator);
    }

    /// Events read back out of time order are walked as they stand by the next queued one (`AddEventLater` 0x0064A740 from
    /// the back, stopping after the first strictly earlier): one due between them goes behind the last read, not into a
    /// sorted place.
    #[test]
    fn load_0x0064aad0_leaves_the_order_add_event_later_walks() {
        let mut w = World::default();
        let to = w.hero();
        w.set_clocks(3, 0, 0.0);
        let id = SAVED_PLAIN_EVENTS[0];
        w.load([
            read_event(3, 9000, to, to, id, None),
            read_event(3, 2000, to, to, id, None),
        ]);
        assert!(w.add_event_delta_time(to, 0, 5000, EventData::new(1001), None));
        let times: Vec<(i32, i32)> = w.write_event_queue().iter().map(|e| (e.day, e.time)).collect();
        assert_eq!(times, [(3, 9000), (3, 2000), (3, 5000)]);
    }

    /// Each record holds the object the event goes to (+0x10, field 0x40FA) and the id (+0x14, field 0x40FB): a script's
    /// event's id is 10, whatever its own type, and its object is the one it was queued to, not its target field. A plain
    /// event read from a save is written with the caller it was read with (+0xC, field 0x40F9).
    #[test]
    fn write_event_queue_0x0064a9d0_writes_the_object_and_the_id() {
        let mut w = World::default();
        let to = w.hero();
        assert!(w.restore_plain_event(SAVED_PLAIN_EVENTS[2], 7, 8, 1.0));
        let mut e = EventData::new(1001);
        e.creator = 5;
        e.target = 6;
        assert!(w.add_event_delta_time(to, 0, 2000, e, None));
        let written = w.write_event_queue();
        let records: Vec<(u32, i32)> = written.iter().map(|e| (e.target, e.id)).collect();
        assert_eq!(records, [(8, SAVED_PLAIN_EVENTS[2]), (to, SCRIPT_EVENT)]);
        assert_eq!(written[0].caller, 7);
    }

    /// Ids 10 and 24 are written with their data (`CAIEvent::WriteToSave` 0x0079BF10 to `WriteToSaveWithData` 0x0079BED0, field
    /// 0x410A): the event's type, creator, target, script and arrays; every other id the five base fields alone.
    #[test]
    fn write_event_queue_0x0064a9d0_writes_data_for_ids_10_and_24_alone() {
        let mut w = World::default();
        let to = w.hero();
        let mut e = EventData::new(1001);
        e.creator = 5;
        e.ints = vec![1, 2];
        assert!(w.add_event_delta_time(to, 0, 0, e, Some("s".into())));
        assert!(w.restore_plain_event(destroy::DESTROY_EVENT, to, to, 1.0));
        location_event(&mut w, to, 2.0);
        let written = w.write_event_queue();
        let script = written[0].data.expect("id 10 with its data");
        assert_eq!((script.event.kind, script.event.creator), (1001, 5));
        assert_eq!(script.event.ints, [1, 2]);
        assert_eq!(script.script.as_deref(), Some("s"));
        assert!(written[1].data.is_none(), "a plain event writes its base fields alone");
        let location = written[2].data.expect("id 24 with its data");
        assert_eq!((location.event.kind, location.event.ints.as_slice()), (1004, &[3][..]));
    }

    /// An event of `kind` due at `at`, to be put on the queue as a save's is.
    fn restored(kind: i32, at: f64) -> Queued {
        Queued {
            at,
            event: EventData::new(kind),
            script: None,
        }
    }

    /// `AddEventNow` (0x00649E40) walks the list from the front and puts the new event in front of the first whose time is
    /// strictly later (`CompareTimes` answering 1, 0x00649F40, the insert at 0x00649F56), not by a search of a sorted list:
    /// in a queue a save left out of order the first later event found from the front is the one it goes before.
    #[test]
    fn add_event_now_0x00649e40_goes_before_the_first_later_event_from_the_front() {
        let mut w = World::default();
        let to = w.hero();
        w.add_event_delta_time(to, 2, 0, EventData::new(1), None);
        w.add_event_delta_time(to, 3, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 1, 0, EventData::new(3), None);
        assert_eq!(kinds(&w), [3, 1, 2]);

        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 1.0));
        w.queue_restored(to, restored(2, 5.0));
        w.queue_restored(to, restored(3, 2.0));
        w.now = 3.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        assert_eq!(
            kinds(&w),
            [1, 4, 2, 3],
            "before the first later one, the earlier one behind it passed by"
        );
    }

    /// An event of the same time is not later (`CompareTimes` answers 0, the walk goes on, 0x00649F64): the new event goes
    /// behind every one due with it, those `AddEventLater` put there included, so events due together come out oldest first.
    #[test]
    fn add_event_now_0x00649e40_goes_behind_the_events_of_its_time() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 0.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(1), None);
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        w.add_event_delta_time(to, 0, 0, EventData::new(3), None);
        w.queue_restored(to, restored(4, 1.0));
        w.queue_restored(to, restored(5, 9.0));
        w.add_event_delta_time(to, 0, 0, EventData::new(6), None);
        assert_eq!(kinds(&w), [1, 2, 3, 4, 6, 5]);
    }

    /// With no event later than it (an empty list, `CMP byte [ESP+0x24], BL; JZ` at 0x00649EE2, or a walk to its end) the new
    /// event is appended (`push_back` 0x00698C30 at 0x00649F7F).
    #[test]
    fn add_event_now_0x00649e40_appends_where_none_is_later() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 4.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(1), None);
        assert_eq!(kinds(&w), [1]);
        w.queue_restored(to, restored(2, 3.0));
        w.queue_restored(to, restored(3, 1.0));
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        assert_eq!(kinds(&w), [1, 2, 3, 4]);
    }

    /// Times compare as `CompareTimes` (0x00A35BE0) compares the (day, ms) pairs, day first: an event a day on at an earlier
    /// time of day is later than one late in the day before, and one early in the day before is not later.
    #[test]
    fn add_event_now_0x00649e40_compares_the_day_first() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        // Day 1 at 100 ms.
        w.add_event_delta_time(to, 1, 100, EventData::new(1), None);
        // Day 0 at the day's last second: before it.
        w.now = day - 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(2), None);
        // Day 1 at 50 ms: before it too, behind the day before's.
        w.now = day + 0.05;
        w.add_event_delta_time(to, 0, 0, EventData::new(3), None);
        // Day 1 at 200 ms: behind it.
        w.now = day + 0.2;
        w.add_event_delta_time(to, 0, 0, EventData::new(4), None);
        assert_eq!(kinds(&w), [2, 3, 1, 4]);
    }

    /// `AddEventLater` (0x00649FA0) walks the list from the back (`ECStack::Top` 0x00469870, then `GetPrev` 0x006AD400) and puts
    /// the new event right after the first whose time is strictly earlier (`CompareTimes` answering -1, 0x0064A0A0, the insert
    /// at 0x0064A0B6), not by a search of a sorted list: in a queue a save left out of order the first earlier event found
    /// from the back is the one it follows.
    #[test]
    fn add_event_later_0x00649fa0_goes_after_the_first_earlier_event_from_the_back() {
        let mut w = World::default();
        let to = w.hero();
        w.add_event_delta_time(to, 0, 2000, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 3000, EventData::new(2), None);
        w.add_event_delta_time(to, 0, 1000, EventData::new(3), None);
        w.add_event_delta_time(to, 0, 2500, EventData::new(4), None);
        assert_eq!(kinds(&w), [3, 1, 4, 2]);

        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 5.0));
        w.queue_restored(to, restored(2, 1.0));
        w.queue_restored(to, restored(3, 4.0));
        w.now = 2.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(4), None);
        assert_eq!(
            kinds(&w),
            [1, 2, 4, 3],
            "after the first earlier one from the back, the later one before it passed by"
        );
    }

    /// An event of the same time is not earlier (`CompareTimes` answers 0, the walk goes on back): the new event goes in
    /// front of every one due with it, those `AddEventNow` put there included, so events due together come out newest first.
    #[test]
    fn add_event_later_0x00649fa0_goes_before_the_events_of_its_time() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(5, 0.2));
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 0, EventData::new(6), None);
        w.now = 0.5;
        w.add_event_delta_time(to, 0, 500, EventData::new(1), None);
        w.add_event_delta_time(to, 0, 500, EventData::new(2), None);
        assert_eq!(kinds(&w), [5, 2, 1, 6]);
    }

    /// With no event earlier than it (an empty list, `CMP byte [ESP+0x24], BL; JZ` at 0x0064A042, or a walk past the front)
    /// the new event goes in front of all (0x0073CCD0 at 0x0064A0DF, the node linked before the head's first).
    #[test]
    fn add_event_later_0x00649fa0_goes_to_the_front_where_none_is_earlier() {
        let mut w = World::default();
        let to = w.hero();
        w.add_event_delta_time(to, 0, 3000, EventData::new(1), None);
        assert_eq!(kinds(&w), [1]);
        w.queue_restored(to, restored(2, 5.0));
        w.now = 2.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(3), None);
        assert_eq!(kinds(&w), [3, 1, 2]);
    }

    /// Times compare as `CompareTimes` (0x00A35BE0) compares the (day, ms) pairs, day first: an event late in a day is earlier
    /// than one early in the next, and one later in the next day is not earlier.
    #[test]
    fn add_event_later_0x00649fa0_compares_the_day_first() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        // Day 1 at 100 ms.
        w.add_event_delta_time(to, 1, 100, EventData::new(1), None);
        // Day 0 at the day's last second: in front of it.
        w.now = day - 2.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(2), None);
        // Day 1 at 50 ms: after the day before's, in front of day 1's 100 ms.
        w.now = day;
        w.add_event_delta_time(to, 0, 50, EventData::new(3), None);
        // Day 1 at 200 ms: behind it.
        w.add_event_delta_time(to, 0, 200, EventData::new(4), None);
        assert_eq!(kinds(&w), [2, 3, 1, 4]);
    }

    /// The kinds the drain hands on now, in order.
    fn drained(w: &mut World) -> Vec<i32> {
        std::iter::from_fn(|| w.next_due()).map(|q| q.event.kind).collect()
    }

    /// `IsFrontEventDue` (0x006499D0): with the queue empty (+0x50 is 0, 0x006499D4) nothing is due.
    #[test]
    fn is_front_event_due_0x006499d0_has_nothing_due_with_the_queue_empty() {
        let mut w = World {
            now: 5.0,
            ..World::default()
        };
        assert!(w.next_due().is_none());
    }

    /// `IsFrontEventDue` (0x006499D0): a front event earlier than now is due (`CompareTimes` -1, `SETLE` at 0x00649A0D).
    #[test]
    fn is_front_event_due_0x006499d0_hands_on_a_front_earlier_than_now() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 2.0));
        w.now = 3.0;
        assert_eq!(drained(&mut w), [1]);
        assert!(kinds(&w).is_empty());
    }

    /// `IsFrontEventDue` (0x006499D0): a front event of now's very time is due (`CompareTimes` 0, `SETLE` at 0x00649A0D).
    #[test]
    fn is_front_event_due_0x006499d0_hands_on_a_front_due_exactly_now() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        w.now = 2.0;
        assert_eq!(drained(&mut w), [1]);
    }

    /// `IsFrontEventDue` (0x006499D0): a front event later than now is not due (`CompareTimes` 1, `SETLE` gives 0), and stays.
    #[test]
    fn is_front_event_due_0x006499d0_keeps_a_front_later_than_now() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 1.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        w.now = 1.5;
        assert!(drained(&mut w).is_empty());
        assert_eq!(kinds(&w), [1]);
        w.now = 2.0;
        assert_eq!(drained(&mut w), [1]);
    }

    /// `IsFrontEventDue` (0x006499D0) reads the list's front alone (0x006499DF): in a queue a save left out of order, a due
    /// event behind one not yet due waits with it, and both go once the front is due.
    #[test]
    fn is_front_event_due_0x006499d0_looks_at_the_front_alone() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 5.0));
        w.queue_restored(to, restored(2, 1.0));
        w.now = 2.0;
        assert!(drained(&mut w).is_empty(), "the due event behind the front waits");
        assert_eq!(kinds(&w), [1, 2]);
        w.now = 5.0;
        assert_eq!(drained(&mut w), [1, 2]);
    }

    /// `IsFrontEventDue` (0x006499D0) compares as `CompareTimes` (0x00A35BE0), day first: an event late on day 0 is due early
    /// on day 1, and one early on day 1 is not due late on day 0.
    #[test]
    fn is_front_event_due_0x006499d0_compares_the_day_first() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        // Day 0, a second before its end.
        w.now = day - 2.0;
        w.add_event_delta_time(to, 0, 1000, EventData::new(1), None);
        // Day 1 at 100 ms.
        w.now = day;
        w.add_event_delta_time(to, 0, 100, EventData::new(2), None);
        w.now = day - 1.5;
        assert!(drained(&mut w).is_empty(), "late on day 0, before either");
        w.now = day + 0.05;
        assert_eq!(drained(&mut w), [1], "early on day 1, the day before's is due");
        assert_eq!(kinds(&w), [2]);
        w.now = day + 0.1;
        assert_eq!(drained(&mut w), [2]);
    }

    /// `AIMaster::EventPending` (0x0064A850): with the queue empty (`IsEmpty` 0x0064A610 answering 1) nothing is pending,
    /// also once the last event has been handed on.
    #[test]
    fn event_pending_0x0064a850_has_nothing_pending_with_the_queue_empty() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 3.0;
        assert!(w.next_due_to().is_none());
        w.queue_restored(to, restored(1, 1.0));
        assert_eq!(drained(&mut w), [1]);
        assert!(w.next_due_to().is_none(), "the queue drained, nothing more is pending");
    }

    /// `AIMaster::EventPending` (0x0064A850): a front event of the world's very time is pending (`CompareTimes` 0, `SETLE`
    /// at 0x0064A894).
    #[test]
    fn event_pending_0x0064a850_a_front_due_exactly_now_is_pending() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 4.0));
        w.now = 4.0;
        assert_eq!(drained(&mut w), [1]);
    }

    /// `AIMaster::EventPending` (0x0064A850): a front event earlier than the world's time is pending (`CompareTimes` -1).
    #[test]
    fn event_pending_0x0064a850_a_front_earlier_than_now_is_pending() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 1.0));
        w.queue_restored(to, restored(2, 2.0));
        w.now = 10.0;
        assert_eq!(drained(&mut w), [1, 2]);
    }

    /// `AIMaster::EventPending` (0x0064A850): a front event later than the world's time is not pending (`CompareTimes` 1),
    /// and stays queued until its time.
    #[test]
    fn event_pending_0x0064a850_a_front_later_than_now_is_not_pending() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 4.0));
        w.now = 3.999;
        assert!(drained(&mut w).is_empty());
        assert_eq!(kinds(&w), [1]);
        w.now = 4.0;
        assert_eq!(drained(&mut w), [1]);
    }

    /// `AIMaster::EventPending` (0x0064A850) reads the front alone (`GetFrontValue` 0x0064A5E0): a due event behind a front
    /// not yet due is not pending, and goes after the front once that is due.
    #[test]
    fn event_pending_0x0064a850_looks_at_the_front_alone() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 8.0));
        w.queue_restored(to, restored(2, 0.0));
        w.now = 7.0;
        assert!(drained(&mut w).is_empty());
        assert_eq!(kinds(&w), [1, 2]);
        w.now = 8.0;
        assert_eq!(drained(&mut w), [1, 2]);
    }

    /// `AIMaster::EventPending` (0x0064A850) compares through `CompareTimes` (0x00A35BE0), day first: an event late on day 0
    /// is pending early on day 1, and one early on day 1 is not pending late on day 0.
    #[test]
    fn event_pending_0x0064a850_compares_the_day_first() {
        let mut w = World::default();
        let to = w.hero();
        let day = f64::from(DAY_SECONDS);
        w.queue_restored(to, restored(1, day - 1.0));
        w.queue_restored(to, restored(2, day + 0.5));
        w.now = day - 2.0;
        assert!(drained(&mut w).is_empty());
        w.now = day + 0.1;
        assert_eq!(drained(&mut w), [1]);
        assert_eq!(kinds(&w), [2]);
        w.now = day + 0.5;
        assert_eq!(drained(&mut w), [2]);
    }

    /// `PopFrontEvent` (0x00649A20): with the queue empty (+0x50 is 0, 0x00649A24) nothing is popped (null, 0x00649A26)
    /// and the queue stays empty; a later event queued is then handed on whole.
    #[test]
    fn pop_front_event_0x00649a20_pops_nothing_from_an_empty_queue() {
        let mut w = World::default();
        let to = w.hero();
        w.now = 5.0;
        assert!(w.next_due_to().is_none());
        assert!(kinds(&w).is_empty());
        w.queue_restored(to, restored(1, 4.0));
        let (got_to, q) = w.next_due_to().expect("the queued event is popped");
        assert_eq!((got_to, q.event.kind, q.at), (to, 1, 4.0));
        assert!(kinds(&w).is_empty());
    }

    /// `PopFrontEvent` (0x00649A20) takes the list's front (`ListQueue::PopFront`, 0x005671E0), not the earliest: in a queue
    /// a save left out of order, with both due, the front goes first though the one behind it is earlier.
    #[test]
    fn pop_front_event_0x00649a20_takes_the_front() {
        let mut w = World::default();
        let to = w.hero();
        w.queue_restored(to, restored(1, 2.0));
        w.queue_restored(to, restored(2, 1.0));
        w.now = 3.0;
        let (got_to, q) = w.next_due_to().expect("the front is due");
        assert_eq!((got_to, q.event.kind), (to, 1));
        assert_eq!(
            kinds(&w),
            [2],
            "the front is removed; the one behind it is now the front"
        );
    }

    /// `PopFrontEvent` (0x00649A20) removes one event a pop: those behind the front stay queued in their order.
    #[test]
    fn pop_front_event_0x00649a20_removes_one_event_a_pop() {
        let mut w = World::default();
        let to = w.hero();
        for kind in 1..=3 {
            w.queue_restored(to, restored(kind, 1.0));
        }
        w.now = 2.0;
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(1));
        assert_eq!(kinds(&w), [2, 3]);
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(2));
        assert_eq!(kinds(&w), [3]);
        assert_eq!(w.next_due().map(|q| q.event.kind), Some(3));
        assert!(kinds(&w).is_empty());
        assert!(w.next_due().is_none());
    }

    /// Fixture: plain events as a save holds them, each (id, caller, target, due), in the order read.
    const FIRST_EVENT: (i32, u32, u32, f64) = (6, 1, 2, 5.0);

    /// Fixture: a second plain event, of an id `ReadFromSave` has no case for.
    const SECOND_EVENT: (i32, u32, u32, f64) = (17, 3, 4, 6.0);

    /// Fixture: the item's use of its stack (id 0x10), due before the test's clock.
    const ITEM_USE_EVENT: (i32, u32, u32, f64) = (0x10, 5, 6, 7.0);

    /// Fixture: a plain event of an id `ReadFromSave` has no case for.
    const UNMODELLED_EVENT: (i32, u32, u32, f64) = (99, 7, 8, 8.0);

    /// Fixture: a destroy a save holds, as the rows above are (id 0xB, `DestroyObject`'s).
    const SAVED_DESTROY: (i32, u32, u32, f64) = (crate::world::destroy::DESTROY_EVENT, 9, 10, 9.0);

    /// `AIMaster::WriteEventQueue` (0x0064A9D0) writes each event of the queue whatever its type, but `CAIEvent::ReadFromSave`
    /// (0x0079C0C0) keeps a plain record only for the types of its switch at 0x0079C0F0 (6, 7, 0xB, 0xC, 0xD, 0x10, 0x1B):
    /// another is deleted on load (0x0064ABBF). The kept ones stay with their caller and target, in the order read, until
    /// due.
    #[test]
    fn read_from_save_0x0079c0c0_keeps_the_switchs_types_in_the_order_read() {
        let mut w = crate::world::World::default();
        let read = [
            FIRST_EVENT,
            SECOND_EVENT,
            ITEM_USE_EVENT,
            UNMODELLED_EVENT,
            SAVED_DESTROY,
        ];
        let kept: Vec<bool> = read
            .iter()
            .map(|&(id, caller, target, at)| w.restore_plain_event(id, caller, target, at))
            .collect();
        assert_eq!(kept, [true, false, true, false, true]);
        let queued = |w: &crate::world::World| {
            w.pending_events()
                .into_iter()
                .map(|(to, q)| (q.event.kind, q.event.creator, to, q.at))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            queued(&w),
            [FIRST_EVENT, ITEM_USE_EVENT, SAVED_DESTROY],
            "in the order read, a destroy like the rest"
        );
        /// Fixture: a clock past the first event's due time and before the item's.
        const CLOCK: f64 = 6.5;
        w.now = CLOCK;
        w.stack_uses_due();
        let ids: Vec<_> = queued(&w).iter().map(|e| e.0).collect();
        assert_eq!(
            ids,
            [ITEM_USE_EVENT.0, SAVED_DESTROY.0],
            "due ones are delivered and freed"
        );
        assert!(w.next_due().is_none(), "a plain event is handed to no script");
    }

    /// `CCPlaceable::EventHandler` (0x0074D030) hands every type but 0x19 to `CCObject::EventHandler` (0x00698A50, the call at
    /// 0x0074D08B): a script event queued for a placeable is delivered to it for its script, as to any object.
    #[test]
    fn placeable_event_handler_0x0074d030_delivers_a_script_event_as_the_base() {
        let mut w = crate::world::World::default();
        let placeable = w.add(
            ObjectType::Placeable,
            "p",
            "p",
            crate::scripting::value::OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        let mut event = crate::scripting::events::EventData::new(SCRIPT_EVENT);
        event.target = placeable;
        w.queue(crate::scripting::events::Queued {
            at: w.now,
            event,
            script: None,
        });
        let (to, q) = w.next_due_to().expect("the script event is due");
        assert_eq!((to, q.event.kind), (placeable, SCRIPT_EVENT));
    }

    /// `CCPlaceable::EventHandler` (0x0074D030): a plain event the base handler has no case for comes to nothing on a placeable.
    /// The item's 0x10 (`CCItem::EventHandler` 0x00753B10) uses up a stack, but the placeable is neither consumed nor destroyed,
    /// and no script is run for it.
    #[test]
    fn placeable_event_handler_0x0074d030_passes_a_plain_event_by() {
        let mut w = crate::world::World::default();
        let placeable = w.add(
            ObjectType::Placeable,
            "p",
            "p",
            crate::scripting::value::OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        assert!(w.restore_plain_event(0x10, placeable, placeable, 1.0));
        w.now = 2.0;
        assert!(w.next_due().is_none(), "no script for a plain event");
        assert!(w.get(placeable).is_some(), "the placeable is kept");
        assert!(w.pending_events().is_empty(), "the event is delivered and freed");
    }
}
