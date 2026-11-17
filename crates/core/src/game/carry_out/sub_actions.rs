//! What a command under way is made of: the list of its sub-actions on its owner.
//!
//! For the game a command (wait, walk there, use that door, talk to her) is not one long action but a short list of
//! steps. When the owner's step starts a command, its kind's start puts the command's steps on the owner's list
//! ([`started`], the exe's start handlers through `CCObject::AddSubAction` 0x0073D4D0). Each later step of the owner runs
//! the list from its front with the step's milliseconds (the runner, [`crate::game::carry_out::step_commands`]): the
//! front's handler answers going on, done or a failure; a done one leaves the list and the next runs with the time left;
//! the command is over when the list is empty, and the owner's next step ends it with success. A clear empties the list
//! ([`SubActionList::release`]), and a soft clear asks the front's byte whether it gives way
//! ([`SubActionList::front_gives_way`]). A save writes the list as it stands ([`SubActionList::saved`]) and a load
//! reads it back ([`loaded`]); no start runs again.
//!
//! In order: the list ([`SubActionList`], the exe's `CurrentActionQueue` 0x00745AE0 less its command, which is
//! `Object::current`), one listed step ([`Entry`]: the exe's `SubAction` record 0x00742120), the kinds and what each keeps
//! ([`SubAction`]), a handler's answer ([`Answer`]), the runner ([`run_current_command`] over its owner's side,
//! [`Runs`]), the start table ([`started`]) and a load's list ([`loaded`]).
//!
//! Departure, for this part of the reshape: the wait, the draw, the walks and their turns, the use, the talk and the
//! interaction are steps of their own here; every other command (an animation, an attack, an ability, a jump, a flight,
//! a weapon switch, an effect's pose, a deathblow) is one [`SubAction::Carried`] entry, carried out by the body's state
//! (`Carrying`) as before the list.

use crate::game::carry_out::step::approach_ranged::{ApproachRanged, move_to_object_start};
use crate::game::carry_out::step::interact::{Interacting, interact_start};
use crate::game::carry_out::step::move_to_location::{MoveToLocation, move_to_location_start};
use crate::game::carry_out::step::move_to_points::{PointsWalk, move_to_points_start};
use crate::game::carry_out::step::talk::start_conversation_start;
use crate::game::carry_out::step::turn::{Turning, turn_start};
use crate::game::carry_out::step::use_object::{ApproachMelee, use_object_start};
use crate::game::commands::{
    CommandData, SHEATHING, SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT,
    SUBACTION_WAIT, Subaction, WAIT,
};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// One step of a command under way, by its kind (the exe's sub-action type, the index of its handler in
/// `CSSubActionHandler`'s table, 0x007AB8D0), with what its handler keeps between its runs (the exe's sub-action data).
#[derive(Clone, Debug)]
pub enum SubAction {
    /// Sub-action 36, `CSSubActionHandler::Wait` 0x007A20C0: holds the list for `ms` milliseconds of the owner's steps,
    /// counted from the step after its first run (its first run gives the entry its length). A save sees it as type 36,
    /// `ms` its int 0.
    Wait { ms: i32 },
    /// Sub-action 48, `CSSubActionHandler::DrawOrSheathe` 0x007A26E0, on its command's data: the body draws or sheathes
    /// (`CommandHost::sheathing`) at its first run (`begun` then set) and the step is done when the body's clip time is out.
    DrawOrSheathe { begun: bool },
    /// Sub-action 14, `CSSubActionHandler::MoveToLocation` 0x007A99B0: a walk to a place.
    MoveToLocation(MoveToLocation),
    /// Sub-action 15, `CSSubActionHandler::ApproachRanged` 0x007AA200: a walk to within a range of an object, following it.
    ApproachRanged(ApproachRanged),
    /// Sub-action 4, `CSSubActionHandler::ApproachMelee` 0x007AA560: a walk to a placeable's use spot.
    ApproachMelee(ApproachMelee),
    /// Sub-action 52, `CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0: a walk through several places.
    MoveToMultiLocations(Box<PointsWalk>),
    /// Sub-actions 42, 40 and 39, `CSSubActionHandler::TurnToward` 0x007A51F0 behind each: a turn where the owner stands.
    Turn(Turning),
    /// Sub-action 21, `CSSubActionHandler::UseObject` 0x007A78F0: the use of `target` (its object 0).
    UseObject { target: u32 },
    /// Sub-action 12, `CSSubActionHandler::Talk` 0x007A3700: the dialogue event given to `target` (its object 0) a step
    /// after its first run (`waited`, its flag 0).
    Talk { target: u32, waited: bool },
    /// Sub-action 53, `CSSubActionHandler::InteractWithObject` 0x007A6EA0: an interaction's sync animation.
    InteractWithObject(Interacting),
    /// Every step of a command whose kinds are not yet in this list: the body's state (`Carrying`) carries them out, as it
    /// did before the list, and the command's carrier ends the entry ([`World::complete`]). `first` is the exe's type of
    /// the first sub-action the command's start adds (the sheet of `CSCommandHandler::Initialize` 0x00747480), which a
    /// save writes.
    Carried { first: u32 },
}

/// Sub-action 48's type, the draw or sheathe (`PUSH 0x30` at 0x00742A9E).
pub const SUBACTION_DRAW_OR_SHEATHE: u32 = 48;
/// Sub-action 21's type, the use itself (`PUSH 0x15` at 0x00745A6C).
pub const SUBACTION_USE_OBJECT: u32 = 21;
/// Sub-action 12's type, the talk (`PUSH 0xC` at 0x007455F9).
pub const SUBACTION_TALK: u32 = 12;
/// Sub-action 53's type, the interaction's sync animation (`PUSH 0x35` at 0x007438F9).
pub const SUBACTION_INTERACT: u32 = 53;

impl SubAction {
    /// The exe's type of this step, as a save writes it (`SubAction::Write` 0x00743C70, the record's +0).
    pub fn number(&self) -> u32 {
        match self {
            Self::Wait { .. } => SUBACTION_WAIT,
            Self::DrawOrSheathe { .. } => SUBACTION_DRAW_OR_SHEATHE,
            Self::MoveToLocation(_) => SUBACTION_APPROACH_POINT,
            Self::ApproachRanged(_) => SUBACTION_APPROACH_OBJECT,
            Self::ApproachMelee(_) => SUBACTION_APPROACH_MELEE,
            Self::MoveToMultiLocations(_) => crate::game::commands::SUBACTION_MOVE_POINTS,
            Self::Turn(turning) => turning.number(),
            Self::UseObject { .. } => SUBACTION_USE_OBJECT,
            Self::Talk { .. } => SUBACTION_TALK,
            Self::InteractWithObject(_) => SUBACTION_INTERACT,
            Self::Carried { first } => *first,
        }
    }

    /// The step's data as a save writes it (`SubAction::Write` 0x00743C70 then `CDataArrays::WriteToSave`): each kind's own
    /// fields at the indices its handler reads them from; a carried command's entry has none (the body's state says more
    /// where it can: `World::saved_commands`' `live`).
    fn write(&self, command: &CommandData, record: &mut Subaction) {
        match self {
            Self::Wait { ms } => record.ints = vec![*ms],
            Self::DrawOrSheathe { begun } => record.flags = vec![*begun],
            Self::MoveToLocation(step) => step.write(record),
            Self::ApproachRanged(step) => step.write(record),
            Self::ApproachMelee(step) => step.write(record),
            Self::MoveToMultiLocations(walk) => *record = walk.saved(command),
            Self::Turn(turning) => turning.write(record),
            Self::UseObject { target } => record.objects = vec![*target],
            Self::Talk { target, waited } => {
                record.objects = vec![*target];
                record.flags = vec![*waited];
            }
            Self::InteractWithObject(st) => st.write(record),
            Self::Carried { .. } => {}
        }
    }

    /// A step read back from a save's record of `kind` for `command` (`CurrentActionQueue::Read` 0x00747100 appends it
    /// as saved, no start run); none for a type this list has no handler of, which the command's carrier then takes.
    fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        let object = record
            .objects
            .first()
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID);
        let flag = record.flags.first().copied().unwrap_or(false);
        Some(match record.kind {
            SUBACTION_WAIT => Self::Wait {
                ms: record.ints.first().copied().unwrap_or(0),
            },
            SUBACTION_DRAW_OR_SHEATHE => Self::DrawOrSheathe { begun: flag },
            SUBACTION_APPROACH_POINT => Self::MoveToLocation(MoveToLocation::read(record)),
            SUBACTION_APPROACH_OBJECT => Self::ApproachRanged(ApproachRanged::read(record)),
            SUBACTION_APPROACH_MELEE => Self::ApproachMelee(ApproachMelee::read(record)),
            crate::game::commands::SUBACTION_MOVE_POINTS => {
                Self::MoveToMultiLocations(Box::new(PointsWalk::read(command, record)?))
            }
            SUBACTION_USE_OBJECT => Self::UseObject { target: object },
            SUBACTION_TALK => Self::Talk {
                target: object,
                waited: flag,
            },
            SUBACTION_INTERACT => Self::InteractWithObject(Interacting::read(record)),
            kind => Self::Turn(Turning::read(kind, record)?),
        })
    }
}

/// One step on the list: its kind, its byte that keeps it from a soft clear, and its time (the exe's record
/// `SubAction`, 0x20 bytes: +4 the byte, +0xC the time spent, +0x14 the length; a length of 0 is untimed).
#[derive(Clone, Debug)]
pub struct Entry {
    pub action: SubAction,
    /// The record's +4: set, a soft clear leaves the command while this step is the list's front
    /// (`CCObject::ClearCurrentCommand` 0x0073C730 at 0x0073C77F).
    pub uninterruptible: bool,
    /// Milliseconds of the owner's steps counted against `length_ms` (+0xC), never past it.
    pub spent_ms: i32,
    /// Its length in milliseconds (+0x14); 0 is untimed, and the runner counts no time against it.
    pub length_ms: i32,
}

impl Entry {
    /// A step as a start adds it (`AddSubAction` 0x0073D4D0: the type, the byte, the length; the time spent 0).
    pub fn new(action: SubAction, uninterruptible: bool) -> Self {
        Self {
            action,
            uninterruptible,
            spent_ms: 0,
            length_ms: 0,
        }
    }

    /// A step as a start adds most: byte 0, so a soft clear ends its command while it is the front.
    pub fn giving_way(action: SubAction) -> Self {
        Self::new(action, false)
    }

    /// What is left of a timed step, milliseconds (`SubAction::RemainingMs` 0x007A1AE0: 0 for a length not above 0).
    pub fn remaining_ms(&self) -> i32 {
        if self.length_ms > 0 {
            self.length_ms - self.spent_ms
        } else {
            0
        }
    }

    /// The runner's count of a step's time before its handler runs (`RunCurrentCommand` 0x0073CB60 at 0x0073CBF0..
    /// 0x0073CC20): a timed step not yet out takes what is left of the owner's step, `used` of `step_ms` gone already,
    /// never past its length. Answers the time used once it is counted.
    pub fn count(&mut self, used: i32, step_ms: i32) -> i32 {
        if self.length_ms > 0 && self.spent_ms < self.length_ms {
            let taken = (self.length_ms - self.spent_ms).min(step_ms - used);
            self.spent_ms += taken;
            return used + taken;
        }
        used
    }

    /// The step as a save writes it (`SubAction::Write` 0x00743C70: the type, the +4 byte, the time spent, the length,
    /// the data).
    fn saved(&self, command: &CommandData) -> Subaction {
        let mut record = Subaction::default();
        self.action.write(command, &mut record);
        Subaction {
            kind: self.action.number(),
            flag: self.uninterruptible,
            elapsed_ms: self.spent_ms,
            last_ms: self.spent_ms,
            length_ms: self.length_ms,
            ..record
        }
    }

    /// The step a save's record holds (`CurrentActionQueue::Read` 0x00747100), its byte and time as saved.
    fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        Some(Entry {
            action: SubAction::read(command, record)?,
            uninterruptible: record.flag,
            spent_ms: record.elapsed_ms,
            length_ms: record.length_ms,
        })
    }
}

/// A step's answer to its run (a handler's return value, which `RunCurrentCommand` 0x0073CB60 reads).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// 0: it stays at the front and nothing behind it runs in this step.
    GoingOn,
    /// 1: it leaves the list and the next step on it runs with the time left.
    Done,
    /// Any other number: the command ends in this step with it as its result (the scripts' COMMAND_FAILED_* values).
    Failed(i32),
}

/// What the runner asks of the owner's side: the world the list is on, and one step's run by its kind
/// (`CSSubActionHandler::Execute` 0x007A7300). A creature's side has its body; an object's has none.
pub(crate) trait Runs {
    fn world(&mut self) -> &mut World;
    fn run(&mut self, entry: &mut Entry) -> Answer;
}

/// The list of `object`'s command under way run for a step of `step_ms` milliseconds (`CCObject::RunCurrentCommand`
/// 0x0073CB60), from its front: while the time used is below the step's (`CMP EBP, EDX / JNC` at 0x0073CBEC, so none is
/// run in a step of no time), the front step has the time left counted against its length ([`Entry::count`]) and its
/// handler runs. Going on, it stays at the front and the step's time is all used; done, it leaves the list and the walk
/// starts at the front again with the time it did not use; a failure is answered at once. A command ended while a
/// handler ran (a script's clear, a failure the handler ended itself) ends the walk with nothing more to end (the exe
/// answers -2 there, 0x0073CC55, to a `ClearCurrentCommand` that finds no command); a list let go under a handler by its
/// carrier's success ([`World::complete`]) is the command done. Answers the last handler's answer, done for an empty list.
pub(crate) fn run_current_command(runs: &mut dyn Runs, object: u32, step_ms: i32) -> Answer {
    let current = |world: &World| world.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
    let Some(command) = current(runs.world()) else {
        return Answer::Done;
    };
    let mut answer = Answer::Done;
    let mut used = 0;
    loop {
        if step_ms <= used {
            return answer;
        }
        let Some(mut entry) = runs.world().get_mut(object).and_then(|o| o.sub_actions.take_front()) else {
            return answer;
        };
        let counted = entry.count(used, step_ms);
        let ran = runs.run(&mut entry);
        let released = runs.world().get_mut(object).is_none_or(|o| o.sub_actions.end_run());
        if current(runs.world()) != Some(command) {
            return Answer::GoingOn;
        }
        if released {
            return Answer::Done;
        }
        match ran {
            Answer::GoingOn => {
                if let Some(o) = runs.world().get_mut(object) {
                    o.sub_actions.put_back(entry);
                }
                return Answer::GoingOn;
            }
            Answer::Done => {
                used = counted;
                answer = Answer::Done;
            }
            Answer::Failed(result) => return Answer::Failed(result),
        }
    }
}

/// The owner's list of the steps of its command under way (the exe's `CurrentActionQueue`, 0x1C bytes at
/// `CCObject+0x2DC`: +0xC the list, +8 the step whose handler runs now, +4 "the list was released under it"). The
/// runner takes the front out while its handler runs; the list then remembers its byte and whether a clear released the
/// list meanwhile.
#[derive(Clone, Debug, Default)]
pub struct SubActionList {
    entries: Vec<Entry>,
    /// The byte of the step whose handler runs now (+8 set), none between runs.
    running: Option<bool>,
    /// The list was released while a step's handler ran (+4, `ReleaseSubActions` 0x00745B10): that step does not come
    /// back.
    released_under_run: bool,
}

impl SubActionList {
    /// A list of these steps, none running (`CurrentActionQueue::Read` 0x00747100 appends a save's in order).
    pub fn of(entries: Vec<Entry>) -> Self {
        Self {
            entries,
            ..Self::default()
        }
    }

    /// Whether no step is left and none runs: a command under way with such a list is done, and its owner's next step
    /// ends it with success (`StepCommands` 0x0073D320 at 0x0073D360).
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.running.is_none()
    }

    /// The steps waiting, the front first (the running one is not among them).
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Whether a soft clear ends the command (`ClearCurrentCommand` 0x0073C730 at 0x0073C76D..0x0073C77F): an empty list
    /// does, and a front step (the running one first) whose byte is clear.
    pub fn front_gives_way(&self) -> bool {
        match self.running {
            Some(uninterruptible) => !uninterruptible,
            None => self.entries.first().is_none_or(|e| !e.uninterruptible),
        }
    }

    /// The steps let go at a command's end or clear (`CurrentActionQueue::ReleaseSubActions` 0x00745B10): every waiting
    /// one, and the running one marked so the runner does not put it back. The list is then empty, the running step
    /// counted out with it.
    pub fn release(&mut self) {
        self.entries.clear();
        if self.running.take().is_some() {
            self.released_under_run = true;
        }
    }

    /// The front step taken out to run (+8 set to it); none on an empty list.
    pub fn take_front(&mut self) -> Option<Entry> {
        if self.entries.is_empty() {
            return None;
        }
        let front = self.entries.remove(0);
        self.running = Some(front.uninterruptible);
        self.released_under_run = false;
        Some(front)
    }

    /// The run of the step taken out is over (+8 cleared): whether the list was released under it.
    pub fn end_run(&mut self) -> bool {
        self.running = None;
        std::mem::take(&mut self.released_under_run)
    }

    /// A list of one step the body's state carries, of that byte: a command under way, for a test that makes the
    /// command current itself.
    #[cfg(test)]
    pub(crate) fn under_way(uninterruptible: bool) -> Self {
        Self::of(vec![Entry::new(
            SubAction::Carried { first: SUBACTION_WAIT },
            uninterruptible,
        )])
    }

    /// The steps waiting, to be changed by a test that sets a step's state itself.
    #[cfg(test)]
    pub(crate) fn entries_mut(&mut self) -> &mut [Entry] {
        &mut self.entries
    }

    /// The front step's byte as a carrier names it while its own steps change under one entry (the attack's carrier,
    /// `crate::game::swing::AttackState::carry_out`).
    pub fn set_front_uninterruptible(&mut self, uninterruptible: bool) {
        if let Some(front) = self.entries.first_mut() {
            front.uninterruptible = uninterruptible;
        }
    }

    /// The step that answered going on put back at the front.
    pub fn put_back(&mut self, entry: Entry) {
        self.entries.insert(0, entry);
    }

    /// The list as a save writes it for its command (`SubAction::Write` 0x00743C70 for each, in order).
    pub fn saved(&self, command: &CommandData) -> Vec<Subaction> {
        self.entries.iter().map(|e| e.saved(command)).collect()
    }
}

/// The steps a command's start puts on its owner's list (the start handlers of `CSCommandHandler::Initialize` 0x00747480,
/// each through `AddSubAction` 0x0073D4D0), none where the start adds nothing for this owner ([`adds_nothing`]). `data`
/// is the game's tables, which a talk's and an interaction's starts read (the owner's personal space, the sync table).
/// - a Wait, its one wait (`Commands::WaitStart` 0x00742950: 36 on a copy of the data, byte 0, untimed, its int 0 the
///   milliseconds);
/// - a Sheathing by a creature, the wait of its int 1 and then the draw or sheathe (`Commands::SheathingStart` 0x007429F0:
///   36 with byte 0, then 48 with byte 1);
/// - a move to a location, its delay's wait, the walk and the turn to its facing (0x00745630, [`move_to_location_start`]);
/// - a turn, the turn to its facing (`Commands::TurnStart` 0x00742200, [`turn_start`]);
/// - a move to an object, the walk to it or to a placeable's use spot (0x00746F00, [`move_to_object_start`]);
/// - a use of an object, the walk to its use spot and the use (0x00745920, [`use_object_start`]);
/// - a move through places, its walk through them (0x007457C0, [`move_to_points_start`]);
/// - a conversation, the walk up to the listener, the turn and the talk (0x007452A0, [`start_conversation_start`]);
/// - an interaction, the walk, the turn and the sync animation (0x00743690, [`interact_start`]);
/// - any other command, its [`SubAction::Carried`] entry, whose byte is the one the command's first step has as the body's
///   state carries it out ([`carried_uninterruptible`]).
pub fn started(world: &World, data: Option<&dyn Data>, object: u32, command: &CommandData) -> Vec<Entry> {
    use crate::game::commands::{
        INTERACT, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, START_CONVERSATION, TURN, USE_OBJECT,
    };
    if adds_nothing(world, object, command) {
        return Vec::new();
    }
    match command.kind {
        WAIT => vec![Entry::giving_way(SubAction::Wait {
            ms: command.get_integer(0),
        })],
        SHEATHING => sheathing_steps(command),
        MOVE_TO_LOCATION => move_to_location_start(world, object, command),
        TURN => turn_start(command),
        MOVE_TO_OBJECT => move_to_object_start(world, object, command),
        USE_OBJECT => use_object_start(world, object, command),
        MOVE_TO_POINTS => move_to_points_start(world, object, command),
        START_CONVERSATION => start_conversation_start(world, data, object, command),
        INTERACT => interact_start(world, data, object, command),
        kind => vec![Entry::new(
            SubAction::Carried {
                first: first_sub_action(kind),
            },
            carried_uninterruptible(command),
        )],
    }
}

/// A command under way put back by a load, with the sub-actions its save holds (`CurrentActionQueue::Read` 0x00747100
/// appends each as saved and runs no start): its list, and what the body's state is to resume from (`Object::resumed`).
/// - a command whose kinds are the list's own comes back with its steps as saved, each with its byte, time and data (the
///   walks' flag 0 a save writes cleared, so each walk is set up again from where its creature stands: `SubAction::Write`
///   0x00743C70 at 0x00743C9F); a list with none of its steps left begins the command's steps again;
/// - any other command is one [`SubAction::Carried`] entry of the saved list's first type, and the body's state resumes
///   it from the saved list (`crate::game::carry_out::resume_of`).
///
/// An empty saved list is an empty list: the command is done and ends at its owner's first step.
pub fn loaded(command: &CommandData, saved: Vec<Subaction>) -> (Vec<Entry>, Option<Vec<Subaction>>) {
    let Some(front) = saved.first() else {
        return (Vec::new(), None);
    };
    if !has_own_steps(command.kind) {
        let carried = Entry::new(
            SubAction::Carried { first: front.kind },
            carried_uninterruptible(command),
        );
        return (vec![carried], Some(saved));
    }
    let steps: Vec<Entry> = saved.iter().filter_map(|record| Entry::read(command, record)).collect();
    if !steps.is_empty() {
        return (steps, None);
    }
    // No step of its own read: the command's steps begin again. Only the wait and the sheathing are begun so with no
    // world to ask; any other kind is ended by its owner's first step, as an empty list is.
    match command.kind {
        SHEATHING => (sheathing_steps(command), None),
        WAIT => {
            let ms = command.get_integer(0);
            (vec![Entry::giving_way(SubAction::Wait { ms })], None)
        }
        _ => (Vec::new(), None),
    }
}

/// Whether a command's kind puts steps of the list's own on it ([`started`]), so that its save is the list's.
fn has_own_steps(kind: i32) -> bool {
    use crate::game::commands::{
        INTERACT, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, START_CONVERSATION, TURN, USE_OBJECT,
    };
    matches!(
        kind,
        WAIT | SHEATHING
            | MOVE_TO_LOCATION
            | TURN
            | MOVE_TO_OBJECT
            | USE_OBJECT
            | MOVE_TO_POINTS
            | START_CONVERSATION
            | INTERACT
    )
}

/// A Sheathing's two steps as its start adds them (`Commands::SheathingStart` 0x007429F0): the wait of the command's int 1
/// milliseconds (36, byte 0, `PUSH 0` at 0x00742A5C), then the draw or sheathe on its data (48, byte 1, `PUSH 0x1` at
/// 0x00742A99).
fn sheathing_steps(command: &CommandData) -> Vec<Entry> {
    vec![
        Entry::giving_way(SubAction::Wait {
            ms: command.ints.get(1).copied().unwrap_or(0),
        }),
        Entry::new(SubAction::DrawOrSheathe { begun: false }, true),
    ]
}

/// Whether a command's start adds no step for this owner, so that the command is under way with an empty list and ends
/// with success at the owner's next step (`CSCommandHandler::Start` 0x00742DA0 ignores the start's answer; `StepCommands`
/// 0x0073D320 ends a command with an empty list): CommandEquipItem and CommandUnequipItem always (their start, 0x007421D0,
/// answers 1 and adds nothing); a move to an object that is not there (0x00746F00); and the starts that add their steps
/// only through the owner's creature cast (its slot +0x10), for an owner that is no creature: a move to a location
/// (0x00745630), through places (0x007457C0, `JZ` at 0x007457F7), to an object (0x00746F00), a conversation (0x007452A0,
/// `JZ 0x00745606` at 0x00745309), a fly (0x00742C30), a sheathing (0x007429F0), a weapon switch (0x00743570), an
/// ExecuteEffect (0x00742B70) and a drive (0x00745870).
pub fn adds_nothing(world: &World, object: u32, command: &CommandData) -> bool {
    use crate::game::commands::{
        DRIVE, EQUIP_ITEM, EXECUTE_EFFECT, FLY, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, START_CONVERSATION,
        SWITCH_WEAPON_SETS, UNEQUIP_ITEM,
    };
    let creature = world.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
    match command.kind {
        EQUIP_ITEM | UNEQUIP_ITEM => true,
        MOVE_TO_OBJECT => !creature || command.objects.first().is_none_or(|&t| world.get(t).is_none()),
        MOVE_TO_LOCATION | START_CONVERSATION | MOVE_TO_POINTS | FLY | SHEATHING | SWITCH_WEAPON_SETS
        | EXECUTE_EFFECT | DRIVE => !creature,
        _ => false,
    }
}

/// The byte of a carried command's first step as its start adds it, so that a soft clear reads it at the list's front
/// (`ClearCurrentCommand` 0x0073C730 at 0x0073C77F). Every start adds its steps with byte 0 (`AddSubAction(.., 0, ..)`:
/// the attack 0x00742FD0, the fly 0x00742C30, the jumps 0x00742770 and 0x007426D0, the ExecuteEffect 0x00742B70, the
/// ability's approach 0x00743F50), but for these: the weapon switch (22 and 48 with byte 1, 0x00743570), a PlayAnimation
/// whose flag 7 is clear (37 with `GetFlag(7) == 0`, `SETZ` at 0x0074497B; the idle twitch sets flag 7,
/// `UpdateIdleTwitch` 0x006AB6E0). Kept as they were before the list, as departures: a deathblow (its cast's byte is
/// `AddPlayAnimationSubAction`'s, which this part leaves) and a use of an ability (its conjure and cast, 7 and 8 with
/// byte 1 at 0x007A83F0, are phases of the use's carrier, which this part does not have name its front's byte), both
/// kept from a soft clear throughout. An attack's carrier names its own front's byte as its swing begins
/// (`crate::game::swing::AttackState::carry_out`).
pub fn carried_uninterruptible(command: &CommandData) -> bool {
    use crate::game::commands::{
        DEATHBLOW, PLAY_ANIMATION, SWITCH_WEAPON_SETS, USE_ABILITY, queue::PLAY_INTERRUPTIBLE_FLAG,
    };
    match command.kind {
        SWITCH_WEAPON_SETS | DEATHBLOW | USE_ABILITY => true,
        PLAY_ANIMATION => !command.flag(PLAY_INTERRUPTIBLE_FLAG),
        _ => false,
    }
}

/// The exe's type of the first step a carried command's start adds (the sheet's table of starts,
/// `CSCommandHandler::Initialize` 0x00747480): what a save of a carried command writes as its list's front. A kind with
/// no start that adds a step answers the wait's type, which a load reads as nothing to resume.
fn first_sub_action(kind: i32) -> u32 {
    use crate::game::commands::{
        ATTACK, DEATHBLOW, DRIVE, EXECUTE_EFFECT, FLY, JUMP_TO_LOCATION, JUMP_TO_OBJECT, PLAY_ANIMATION,
        SUBACTION_ANIMATION, SWITCH_WEAPON_SETS, USE_ABILITY,
    };
    match kind {
        // The approach to the ring (4) or to range (15); 4 is the melee one, which a load begins again either way.
        ATTACK | USE_ABILITY => SUBACTION_APPROACH_MELEE,
        JUMP_TO_OBJECT => SUBACTION_JUMP_TO_OBJECT,
        JUMP_TO_LOCATION => SUBACTION_JUMP_TO_LOCATION,
        PLAY_ANIMATION | DEATHBLOW => SUBACTION_ANIMATION,
        EXECUTE_EFFECT => crate::game::commands::SUBACTION_EXECUTE_EFFECT,
        DRIVE => SUBACTION_DRIVE,
        SWITCH_WEAPON_SETS => SUBACTION_SWITCH_WEAPON_SET,
        FLY => SUBACTION_FLY,
        _ => SUBACTION_WAIT,
    }
}

/// The keys' drive (16, `CSSubActionHandler::Drive` 0x007A8C20).
const SUBACTION_DRIVE: u32 = 16;
/// The weapon set switched (22, added by `SwitchWeaponSetsStart` 0x00743570).
const SUBACTION_SWITCH_WEAPON_SET: u32 = 22;
/// The jumps (32 to an object, 33 to a location: `JumpToObjectStart` 0x007426D0, `JumpToLocationStart` 0x00742770).
const SUBACTION_JUMP_TO_OBJECT: u32 = 32;
const SUBACTION_JUMP_TO_LOCATION: u32 = SUBACTION_JUMP_TO_OBJECT + 1;
/// The flight (47, `FlyStart` 0x00742C30).
const SUBACTION_FLY: u32 = 47;

#[cfg(test)]
mod tests {
    use super::*;

    /// A runner's side that answers each run from a script: the steps it ran with the time spent at each run, and, where
    /// asked, a clear or a carrier's success made during a run.
    struct Scripted {
        world: World,
        object: u32,
        answers: Vec<Answer>,
        ran: Vec<(u32, i32)>,
        during: Option<During>,
    }

    /// What a run does to the command besides answering.
    #[derive(Clone, Copy)]
    enum During {
        /// A script's hard clear ends the command.
        Clear,
        /// The command's carrier tells its success ([`World::complete`]).
        CarrierDone,
    }

    impl Runs for Scripted {
        fn world(&mut self) -> &mut World {
            &mut self.world
        }

        fn run(&mut self, entry: &mut Entry) -> Answer {
            self.ran.push((entry.action.number(), entry.spent_ms));
            match self.during.take() {
                Some(During::Clear) => {
                    self.world.clear_current_command(self.object, true, false);
                }
                Some(During::CarrierDone) => self.world.complete(self.object, crate::game::commands::SUCCESSFUL),
                None => {}
            }
            if self.answers.is_empty() {
                Answer::GoingOn
            } else {
                self.answers.remove(0)
            }
        }
    }

    /// An owner with a command under way whose list is `entries`, its handlers answering `answers` in turn.
    fn scripted(entries: Vec<Entry>, answers: Vec<Answer>) -> Scripted {
        let mut world = World::default();
        let object = world.hero();
        let o = world.get_mut(object).expect("the hero");
        o.current = Some(CommandData {
            id: 1,
            kind: WAIT,
            ..CommandData::default()
        });
        o.sub_actions = SubActionList::of(entries);
        Scripted {
            world,
            object,
            answers,
            ran: Vec::new(),
            during: None,
        }
    }

    /// A wait of `ms` with that length already taken (0: untimed, its first run not yet made).
    fn wait(ms: i32, length_ms: i32) -> Entry {
        Entry {
            length_ms,
            ..Entry::new(SubAction::Wait { ms }, false)
        }
    }

    /// A draw or sheathe as a Sheathing's start adds it.
    fn draw() -> Entry {
        Entry::new(SubAction::DrawOrSheathe { begun: false }, true)
    }

    /// The types of the steps left on the owner's list.
    fn left(s: &Scripted) -> Vec<u32> {
        s.world
            .get(s.object)
            .expect("the hero")
            .sub_actions
            .entries()
            .iter()
            .map(|e| e.action.number())
            .collect()
    }

    /// The runner's rules (`CCObject::RunCurrentCommand` 0x0073CB60), each a named case: the list, the handlers' answers
    /// and the step's milliseconds; what ran (each step's type and its time spent as it ran), what is left, the answer.
    #[test]
    fn the_runner_takes_the_lists_front_for_the_steps_time() {
        struct Case {
            name: &'static str,
            list: Vec<Entry>,
            answers: Vec<Answer>,
            step_ms: i32,
            ran: Vec<(u32, i32)>,
            left: Vec<u32>,
            answer: Answer,
        }
        let nearly_out = |spent_ms| Entry {
            spent_ms,
            ..wait(500, 500)
        };
        let cases = [
            Case {
                name: "a step of no time runs nothing",
                list: vec![wait(0, 0), draw()],
                answers: vec![Answer::Done, Answer::Done],
                step_ms: 0,
                ran: vec![],
                left: vec![36, 48],
                answer: Answer::Done,
            },
            Case {
                name: "a step going on stays at the front and nothing behind it runs",
                list: vec![wait(500, 500), draw()],
                answers: vec![Answer::GoingOn],
                step_ms: 100,
                ran: vec![(36, 100)],
                left: vec![36, 48],
                answer: Answer::GoingOn,
            },
            Case {
                name: "an untimed step has no time counted against it",
                list: vec![wait(500, 0)],
                answers: vec![Answer::GoingOn],
                step_ms: 100,
                ran: vec![(36, 0)],
                left: vec![36],
                answer: Answer::GoingOn,
            },
            Case {
                name: "a timed step is counted never past its length",
                list: vec![nearly_out(450)],
                answers: vec![Answer::GoingOn],
                step_ms: 100,
                ran: vec![(36, 500)],
                left: vec![36],
                answer: Answer::GoingOn,
            },
            Case {
                name: "a done step leaves the list and the next runs with the time it left",
                list: vec![nearly_out(450), draw()],
                answers: vec![Answer::Done, Answer::GoingOn],
                step_ms: 100,
                ran: vec![(36, 500), (48, 0)],
                left: vec![48],
                answer: Answer::GoingOn,
            },
            Case {
                name: "a done step that took the whole step leaves the next for the owner's next step",
                list: vec![nearly_out(400), draw()],
                answers: vec![Answer::Done, Answer::GoingOn],
                step_ms: 100,
                ran: vec![(36, 500)],
                left: vec![48],
                answer: Answer::Done,
            },
            Case {
                name: "the last step done empties the list",
                list: vec![wait(0, 0)],
                answers: vec![Answer::Done],
                step_ms: 100,
                ran: vec![(36, 0)],
                left: vec![],
                answer: Answer::Done,
            },
            Case {
                name: "a failure is answered at once and nothing behind it runs",
                list: vec![wait(0, 0), draw()],
                answers: vec![Answer::Failed(-1)],
                step_ms: 100,
                ran: vec![(36, 0)],
                left: vec![48],
                answer: Answer::Failed(-1),
            },
            Case {
                name: "an empty list answers done",
                list: vec![],
                answers: vec![],
                step_ms: 100,
                ran: vec![],
                left: vec![],
                answer: Answer::Done,
            },
        ];
        for case in cases {
            let mut s = scripted(case.list, case.answers);
            let object = s.object;
            let answer = run_current_command(&mut s, object, case.step_ms);
            assert_eq!(s.ran, case.ran, "{}", case.name);
            assert_eq!(left(&s), case.left, "{}", case.name);
            assert_eq!(answer, case.answer, "{}", case.name);
        }
    }

    /// `ReleaseSubActions` (0x00745B10) under a run: a clear that ends the command while a step runs ends the walk with
    /// nothing more for the step to end, and the step does not come back; a carrier's success lets the list go and the
    /// command is done, its owner's next step ending it.
    #[test]
    fn a_list_let_go_under_a_run_does_not_take_its_step_back() {
        let mut s = scripted(vec![wait(500, 500), draw()], vec![Answer::GoingOn]);
        s.during = Some(During::Clear);
        let object = s.object;
        assert_eq!(run_current_command(&mut s, object, 100), Answer::GoingOn);
        let o = s.world.get(object).expect("the hero");
        assert!(o.current.is_none() && o.sub_actions.is_empty());
        assert_eq!(o.previous.as_ref().map(|c| c.id), Some(1));
        let mut s = scripted(vec![wait(500, 500), draw()], vec![Answer::GoingOn]);
        s.during = Some(During::CarrierDone);
        assert_eq!(run_current_command(&mut s, object, 100), Answer::Done);
        assert!(s.world.finished(object), "under way with an empty list");
    }

    /// The soft clear's question (`ClearCurrentCommand` 0x0073C730 at 0x0073C76D..0x0073C77F), named cases: an empty
    /// list gives way, else the running step's byte, else the front's.
    #[test]
    fn a_soft_clear_reads_the_running_step_or_else_the_front() {
        let mut running = SubActionList::of(vec![draw(), wait(0, 0)]);
        assert!(running.take_front().is_some_and(|e| e.uninterruptible));
        let cases = [
            ("an empty list", SubActionList::default(), true),
            (
                "a front that gives way",
                SubActionList::of(vec![wait(0, 0), draw()]),
                true,
            ),
            (
                "a front that does not",
                SubActionList::of(vec![draw(), wait(0, 0)]),
                false,
            ),
            ("a running step that does not, one that does behind it", running, false),
        ];
        for (name, list, gives_way) in cases {
            assert_eq!(list.front_gives_way(), gives_way, "{name}");
        }
    }

    /// The starts' steps (`CSSubActionHandler::Initialize` 0x00747480's starts), named cases: a Wait's one wait, a
    /// Sheathing's wait then its draw (byte 1), a move to a location's delay, walk and turn (0x00745630), a turn's turn
    /// (0x00742200), a creature's use's walk and use (0x00745920), a move to a creature's walk to it (0x00746F00), a talk
    /// to a listener not there its talk alone (0x007452A0), an attack's first step giving way, a weapon switch's not, and
    /// an equip adding nothing. Every walk and turn gives way to a soft clear.
    #[test]
    fn a_start_puts_its_commands_steps_on_the_list() {
        use crate::game::commands::{
            ATTACK, EQUIP_ITEM, MOVE_TO_LOCATION, MOVE_TO_OBJECT, START_CONVERSATION, SWITCH_WEAPON_SETS, TURN,
            USE_OBJECT,
        };
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).expect("the hero").kind = ObjectType::Creature;
        let other = world.add(ObjectType::Creature, "o", "o", world.module(), crate::math::Vec3::X);
        let of = |kind, ints: Vec<i32>| CommandData {
            kind,
            ints,
            ..CommandData::default()
        };
        let toward = |kind, target: u32| CommandData {
            objects: vec![target],
            ..of(kind, vec![])
        };
        let steps = |c: &CommandData| -> Vec<(u32, bool)> {
            started(&world, None, hero, c)
                .iter()
                .map(|e| (e.action.number(), e.uninterruptible))
                .collect()
        };
        let cases = [
            ("a wait", of(WAIT, vec![500]), vec![(36, false)]),
            (
                "a sheathing",
                of(SHEATHING, vec![1, 500]),
                vec![(36, false), (48, true)],
            ),
            (
                "a move to a location",
                of(MOVE_TO_LOCATION, vec![]),
                vec![(36, false), (14, false), (42, false)],
            ),
            ("a turn", of(TURN, vec![]), vec![(42, false)]),
            ("a use", toward(USE_OBJECT, other), vec![(4, false), (21, false)]),
            ("a move to a creature", toward(MOVE_TO_OBJECT, other), vec![(15, false)]),
            (
                "a talk to a listener not there",
                toward(START_CONVERSATION, crate::scripting::value::OBJECT_INVALID),
                vec![(12, false)],
            ),
            ("an attack", of(ATTACK, vec![]), vec![(4, false)]),
            ("a weapon switch", of(SWITCH_WEAPON_SETS, vec![]), vec![(22, true)]),
            ("an equip", of(EQUIP_ITEM, vec![]), vec![]),
        ];
        for (name, command, expected) in cases {
            assert_eq!(steps(&command), expected, "{name}");
        }
    }

    /// `SubAction::Write` (0x00743C70) then `CurrentActionQueue::Read` (0x00747100): a move to a location saved in its
    /// delay's wait comes back as the same three steps, the wait with its time spent and length, the walk not begun and
    /// with the mode its start asked, the turn to the place's facing; nothing for the body's state to resume.
    #[test]
    fn a_saved_list_of_its_own_steps_is_read_back_as_those_steps() {
        use crate::game::commands::{Location, MOVE_TO_LOCATION};
        let way = crate::math::Vec3::Y;
        let command = CommandData {
            kind: MOVE_TO_LOCATION,
            location: Some(Location {
                orientation: Some(way),
                ..Location::default()
            }),
            ..CommandData::default()
        };
        let mut world = World::default();
        let hero = world.hero();
        world.get_mut(hero).expect("the hero").kind = ObjectType::Creature;
        let mut list = SubActionList::of(started(&world, None, hero, &command));
        list.entries_mut()[0] = Entry {
            spent_ms: 120,
            length_ms: 300,
            ..wait(300, 300)
        };
        let (back, resumed) = loaded(&command, list.saved(&command));
        assert!(resumed.is_none(), "nothing for the body's state");
        let [first, walk, turn] = &back[..] else {
            panic!("three steps: {back:?}");
        };
        assert_eq!((first.action.number(), first.spent_ms, first.length_ms), (36, 120, 300));
        let SubAction::MoveToLocation(walk) = &walk.action else {
            panic!("the walk second");
        };
        assert!(!walk.walk.begun && walk.place.is_none());
        assert_eq!(walk.mode, crate::ai::drive::creature_movement_mode(&world, hero));
        assert!(matches!(
            turn.action,
            SubAction::Turn(crate::game::carry_out::Turning {
                toward: crate::game::carry_out::Toward::Facing(v),
                begun: false,
            }) if v == way
        ));
    }
}
