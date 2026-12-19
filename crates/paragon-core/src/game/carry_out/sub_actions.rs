//! What a command under way is made of: the list of its sub-actions on its owner.
//!
//! For the game a command (wait, walk there, use that door, talk to her) is not one long action but a short list of
//! steps. When the owner's step starts a command, its kind's start puts the command's steps on the owner's list
//! ([`started`], the exe's start handlers through `CCObject::AddSubAction` 0x0073D4D0). Each later step of the owner
//! runs the list from its front with the step's milliseconds (the runner, [`crate::game::carry_out::step_commands`]):
//! the front's handler answers going on, done or a failure; a done one leaves the list and the next runs with the time
//! left; the command is over when the list is empty, and the owner's next step ends it with success. A handler may add
//! steps behind it (a flight's clip). A clear empties the list ([`SubActionList::release`]), and a soft clear asks the
//! front's byte whether it gives way ([`SubActionList::front_gives_way`]). A save writes the list as it stands
//! ([`SubActionList::saved`]) and a load reads it back ([`loaded`]); no start runs again.
//!
//! In order: the list ([`SubActionList`], the exe's `CurrentActionQueue` 0x00745AE0 less its command, which is
//! `Orders::current`), one listed step ([`Entry`]: the exe's `SubAction` record 0x00742120), the kinds and what each
//! keeps ([`SubAction`]), a handler's answer ([`Answer`]), the runner ([`run_current_command`] over its owner's side,
//! [`Runs`]), the start table ([`started`]) and a load's list ([`loaded`]).
//!
//! Every command is its steps here, an attack's ([`crate::game::swing::carry_out`]) and a use of an ability's
//! ([`crate::game::cast::use_ability`]) too, run by the one runner.

mod codec;
mod list;
mod start;

pub use codec::loaded;
pub use list::SubActionList;
pub use start::{queue_temporary_trees_removal, started};

use crate::game::carry_out::step::approach_ranged::ApproachRanged;
use crate::game::carry_out::step::move_to_location::MoveToLocation;
use crate::game::carry_out::step::move_to_points::PointsWalk;
use crate::game::carry_out::step::turn::Turning;
use crate::game::carry_out::step::use_object::ApproachMelee;
use crate::game::cast::use_ability::UseAbility;
use crate::game::commands::animation::PlayingAnimation;
use crate::game::commands::{
    SUBACTION_ANIMATION, SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT,
    SUBACTION_EXECUTE_EFFECT, SUBACTION_WAIT, Subaction,
};
use crate::game::data_arrays::DataArrays;
use crate::game::swing::AttackOrder;
use crate::game::swing::carry_out::Strike;
use crate::world::World;
use crate::world::properties::TreeOrder;

/// One step of a command under way, by its kind (the exe's sub-action type, the index of its handler in
/// `CSSubActionHandler`'s table, 0x007AB8D0), with what its handler keeps between its runs (the exe's sub-action data).
#[derive(Clone, Debug)]
pub enum SubAction {
    /// Sub-action 36, `CSSubActionHandler::Wait` 0x007A20C0: holds the list for `ms` milliseconds of the owner's steps,
    /// counted from the step after its first run (its first run gives the entry its length). A save sees it as type 36,
    /// `ms` its int 0.
    Wait { ms: i32 },
    /// Sub-action 48, `CSSubActionHandler::DrawOrSheathe` 0x007A26E0: the body draws or sheathes
    /// (`CommandHost::sheathing`) on the request copied into the step. While the host times its clip here,
    /// `begun` comes from that duration on load. Flag 0 belongs to the request.
    DrawOrSheathe { begun: bool },
    /// Sub-action 14, `CSSubActionHandler::MoveToLocation` 0x007A99B0: a walk to a place.
    MoveToLocation(MoveToLocation),
    /// Sub-action 15, `CSSubActionHandler::ApproachRanged` 0x007AA200: a walk to within a range of an object, following
    /// it.
    ApproachRanged(ApproachRanged),
    /// Sub-action 4, `CSSubActionHandler::ApproachMelee` 0x007AA560: a walk to a placeable's use spot.
    ApproachMelee(ApproachMelee),
    /// Sub-action 52, `CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0: a walk through several places.
    MoveToMultiLocations(Box<PointsWalk>),
    /// Sub-actions 42, 40 and 39, `CSSubActionHandler::TurnToward` 0x007A51F0 behind each: a turn where the owner
    /// stands.
    Turn(Turning),
    /// Sub-action 21, `CSSubActionHandler::UseObject` 0x007A78F0: the use of `target` (its object 0) with `action` (its
    /// int 0), both of the copy of its command's data `Commands::UseObjectStart` (0x00745920) gives it.
    UseObject { target: u32, action: i32 },
    /// Sub-action 12, `CSSubActionHandler::Talk` 0x007A3700: the dialogue event given to `target` (its object 0) a step
    /// after its first run (`waited`, its flag 0).
    Talk { target: u32, waited: bool },
    /// Sub-action 53, `CSSubActionHandler::InteractWithObject` 0x007A6EA0: an interaction's sync animation.
    InteractWithObject,
    /// Sub-action 37, `CSSubActionHandler::PlayAnimation` 0x007A4390: a clip shown for its time (a PlayAnimation's, a
    /// deathblow's cast, a flight's clip).
    /// A load restores the phase. Only the object's loader replays its looping row (0x00698ED0).
    /// The handler skips setup when flag 0 is set.
    PlayAnimation(Box<PlayingAnimation>),
    /// Sub-action 5, `CSSubActionHandler::ApplyOrRemoveAnimationTree` 0x007A2110: a PlayAnimation's tree change.
    ApplyTree(TreeOrder),
    /// Sub-action 5 with its flag 0 set, the handler's other branch (0x007A2110): the owner's temporary trees taken off
    /// (`CCCreature::RemoveTemporaryAnimationTrees` 0x006B5D00), as a draw or sheathe that plays its row's clip puts it
    /// at the back of the list ([`queue_temporary_trees_removal`]).
    RemoveTemporaryTrees,
    /// Sub-action 47, `CSSubActionHandler::Fly` 0x007A2B60: a flight's choice of clip, which adds the clip's play.
    Fly,
    /// Sub-action 32, `CSSubActionHandler::JumpToObject` 0x007A3C80: the jump to the command's object.
    JumpToObject,
    /// Sub-action 33, `CSSubActionHandler::JumpToLocation` 0x007A4100: the jump to the command's location.
    JumpToLocation,
    /// Sub-action 22, `CSSubActionHandler::SwitchWeaponSet` 0x007A1ED0: the weapon set `set` (its int 0) made active.
    SwitchWeaponSet { set: i32 },
    /// Sub-action 51, `CSSubActionHandler::ExecuteEffect` 0x007AAC10: an effect's pose, which the effects carry out and
    /// end; `kept` the record a load put back, which a save writes again while the same effect shows.
    ExecuteEffect { kept: Option<Box<Subaction>> },
    /// Sub-action 16, `CSSubActionHandler::Drive` 0x007A8C20: the drive queued by player steering.
    Drive,
    /// A restored shot, turn attack or legacy cast already started. A swing uses its ordinary handler.
    CountedDown { kind: u32 },
    /// Sub-action 50 of an attack, `CSSubActionHandler::AttackPrepare` 0x007A6150.
    AttackPrepare(AttackOrder),
    /// The wait between Aim and Fire in a restored ranged attack or ability.
    AimWait,
    /// Sub-action 39 of an attack, its turn to the target (`TurnToObject` 0x007A69E0); `turning` its flag 0.
    AttackTurn { order: AttackOrder, turning: bool },
    /// Sub-action 1, 2 or 13. Swing (0x007A87C0) reads the same setup flag before and after a load.
    Strike(Strike),
    /// A step of a use of an ability after its approach (39 or 40; 50; 7; 8).
    Use(Box<UseAbility>),
    /// A step of a use of an ability a load put back (`CurrentActionQueue::Read` 0x00747100 appends each as saved), of
    /// the saved type `kind`: at its first run the use's state is made from the command under way and the step goes on
    /// as that use's [`SubAction::Use`] (`crate::game::carry_out::step::use_ability::resume`).
    Resume { kind: u32 },
    /// Saved record without a handler. Retain it in sequence and fail when the dispatcher reaches it.
    Unsupported { kind: u32 },
}

/// Sub-action 48's type, the draw or sheathe (`PUSH 0x30` at 0x00742A9E).
pub(crate) const SUBACTION_DRAW_OR_SHEATHE: u32 = 48;
/// Sub-action 21's type, the use itself (`PUSH 0x15` at 0x00745A6C).
pub(crate) const SUBACTION_USE_OBJECT: u32 = 21;
/// Sub-action 12's type, the talk (`PUSH 0xC` at 0x007455F9).
pub(crate) const SUBACTION_TALK: u32 = 12;
/// Sub-action 53's type, the interaction's sync animation (`PUSH 0x35` at 0x007438F9).
pub(crate) const SUBACTION_INTERACT: u32 = 53;
/// Sub-action 5's type, a PlayAnimation's tree change (`AddSubAction(5, ..)` in `Commands::PlayAnimationStart`
/// 0x00744870).
pub(crate) const SUBACTION_APPLY_TREE: u32 = 5;
/// The keys' drive (16, `CSSubActionHandler::Drive` 0x007A8C20).
const SUBACTION_DRIVE: u32 = 16;
/// The weapon set switched (22, added by `SwitchWeaponSetsStart` 0x00743570).
const SUBACTION_SWITCH_WEAPON_SET: u32 = 22;
/// The jumps (32 to an object, 33 to a location: `JumpToObjectStart` 0x007426D0, `JumpToLocationStart` 0x00742770).
const SUBACTION_JUMP_TO_OBJECT: u32 = 32;
const SUBACTION_JUMP_TO_LOCATION: u32 = SUBACTION_JUMP_TO_OBJECT + 1;
/// The flight (47, `FlyStart` 0x00742C30).
const SUBACTION_FLY: u32 = 47;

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
            Self::InteractWithObject => SUBACTION_INTERACT,
            Self::PlayAnimation(_) => SUBACTION_ANIMATION,
            Self::ApplyTree(_) | Self::RemoveTemporaryTrees => SUBACTION_APPLY_TREE,
            Self::Fly => SUBACTION_FLY,
            Self::JumpToObject => SUBACTION_JUMP_TO_OBJECT,
            Self::JumpToLocation => SUBACTION_JUMP_TO_LOCATION,
            Self::SwitchWeaponSet { .. } => SUBACTION_SWITCH_WEAPON_SET,
            Self::ExecuteEffect { .. } => SUBACTION_EXECUTE_EFFECT,
            Self::Drive => SUBACTION_DRIVE,
            Self::AimWait => crate::game::commands::SUBACTION_AIM_WAIT,
            Self::AttackPrepare(_) => crate::game::commands::SUBACTION_PENDING,
            Self::AttackTurn { .. } => crate::game::commands::SUBACTION_TURN_OBJECT,
            Self::Strike(strike) => strike.kind.number(),
            Self::Use(step) => step.number(),
            Self::CountedDown { kind } | Self::Resume { kind } | Self::Unsupported { kind } => *kind,
        }
    }
}

/// One step on the list: its kind, its byte that keeps it from a soft clear, its time and the rest of its record (the
/// exe's `SubAction`, 0x20 bytes: +4 the byte, +0x8 the interruptable byte, +0xC the time spent, +0x10 the last time,
/// +0x14 the length, +0x18 the start delay, +0x1C the data; a length of 0 is untimed).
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
    /// The record as a load read it (`SubAction::Read` 0x00744FC0), a new step's empty: the interruptable byte, the
    /// last time and the start delay no handler here writes, and the data under what the step writes of its own; a
    /// save writes them back (`SubAction::Write` 0x00743C70).
    pub record: Subaction,
    /// Until the first run after load, preserve even absent slots and non-boolean flag words verbatim.
    pub(crate) write_payload: bool,
}

impl Entry {
    /// A step as a start adds it (`AddSubAction` 0x0073D4D0: the type, the byte, the length; the time spent 0).
    pub fn new(action: SubAction, uninterruptible: bool) -> Self {
        Self {
            action,
            uninterruptible,
            spent_ms: 0,
            length_ms: 0,
            record: Subaction::default(),
            write_payload: true,
        }
    }

    /// A step as a start adds most: byte 0, so a soft clear ends its command while it is the front.
    pub(crate) fn giving_way(action: SubAction) -> Self {
        Self::new(action, false)
    }

    pub(crate) fn wait(ms: i32) -> Self {
        Self::giving_way(SubAction::Wait { ms })
    }

    pub(crate) fn draw_or_sheathe(data: DataArrays) -> Self {
        let mut entry = Self::new(SubAction::DrawOrSheathe { begun: false }, true);
        entry.record.data = data;
        entry
    }

    /// A switch or attack requests a draw on fresh data (int 0 of 1 at 0x00743631).
    pub(crate) fn draw() -> Self {
        let mut data = DataArrays::default();
        data.set_int(0, super::step::sheathing::DRAW);
        Self::draw_or_sheathe(data)
    }

    /// What is left of a timed step, milliseconds (`SubAction::RemainingMs` 0x007A1AE0: 0 for a length not above 0).
    pub fn remaining_ms(&self) -> i32 {
        if self.length_ms > 0 {
            self.length_ms - self.spent_ms
        } else {
            0
        }
    }

    /// RunCurrentCommand (0x0073CB60) spends a positive start delay only on a timed action.
    fn spend_delay(&mut self, step_ms: i32) -> i32 {
        let delay = self.record.delay_ms;
        if delay > 0 && self.length_ms > 0 {
            self.record.delay_ms = (delay - step_ms).max(0);
            delay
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
}

/// A step's answer to its run (a handler's return value, which `RunCurrentCommand` 0x0073CB60 reads).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// 0: it stays at the front and nothing behind it runs in this step.
    GoingOn,
    /// 1: it leaves the list and the next step on it runs with the time left.
    Done,
    /// Any other number: the command ends in this step with it as its result (the scripts' COMMAND_FAILED_* values, and
    /// COMMAND_LOOPING, 2).
    Failed(i32),
}

/// What the runner asks of the owner's side: the world the list is on, and one step's run by its kind
/// (`CSSubActionHandler::Execute` 0x007A7300). A creature's side has its body; an object's has none.
pub(crate) trait Runs {
    fn world(&mut self) -> &mut World;
    fn run(&mut self, entry: &mut Entry) -> Answer;

    /// `CSSubActionHandler::Execute` (0x007A7300) begins progress on the owner before dispatching the sub-action and
    /// stores progress afterward (`StoreProgress` 0x007A3130) for every tracked kind (`SUBACTION_CONJURE`), even when
    /// the handler fails or finishes on its first tick. A non-creature has no progress record. This is the one place
    /// progress is stored: no handler stores its own, and a conjure its effect holds is kept just short of full here
    /// while it goes on.
    fn execute(&mut self, object: u32, entry: &mut Entry) -> Answer {
        let kind = entry.action.number();
        if entry.spent_ms == 0 {
            crate::game::cast::sub_action_begin(self.world(), object, kind, 0);
        }
        let answer = self.run(entry);
        let result = match answer {
            Answer::GoingOn => 0,
            Answer::Done => 1,
            Answer::Failed(code) => code,
        };
        let spent = if answer == Answer::GoingOn && self.world().effect_clock().is_conjure_held(object) {
            entry.spent_ms.clamp(0, entry.length_ms.saturating_sub(1).max(0))
        } else {
            entry.spent_ms
        };
        crate::game::cast::sub_action_end(self.world(), object, kind, spent, entry.length_ms, result);
        answer
    }
}

/// The list of `object`'s command under way run for a step of `step_ms` milliseconds (`CCObject::RunCurrentCommand`
/// 0x0073CB60), from its front: while the time used is below the step's (`CMP EBP, EDX / JNC` at 0x0073CBEC, so none is
/// run in a step of no time), the front step has the time left counted against its length ([`Entry::count`]) and its
/// handler runs. Going on, it stays at the front and the step's time is all used; done, it leaves the list and the walk
/// starts at the front again with the time it did not use; a failure is answered at once. A command ended while a
/// handler ran (a script's clear, a failure the handler ended itself) ends the walk with nothing more to end (the exe
/// answers -2 there, 0x0073CC55, to a `ClearCurrentCommand` that finds no command); a list let go under a handler by
/// its carrier's success ([`World::complete`]) is the command done. Answers the last handler's answer, done for an
/// empty list.
pub(crate) fn run_current_command(runs: &mut dyn Runs, object: u32, step_ms: i32) -> Answer {
    let current = |world: &World| world.orders(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
    let Some(command) = current(runs.world()) else {
        return Answer::Done;
    };
    let mut answer = Answer::Done;
    let mut used = 0;
    loop {
        let Some((index, mut entry)) = runs
            .world()
            .orders_mut(object)
            .and_then(|o| o.sub_actions.take_ready(&mut used, step_ms.max(0)))
        else {
            return answer;
        };
        entry.write_payload = true;
        let counted = entry.count(used, step_ms);
        let ran = runs.execute(object, &mut entry);
        let released = runs.world().orders_mut(object).is_none_or(|o| o.sub_actions.end_run());
        if current(runs.world()) != Some(command) {
            return Answer::GoingOn;
        }
        if released {
            return Answer::Done;
        }
        match ran {
            Answer::GoingOn => {
                if let Some(o) = runs.world().orders_mut(object) {
                    o.sub_actions.resume_at(index, entry, step_ms);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::commands::SUBACTION_CONJURE;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    struct FixedRun {
        world: World,
        answer: Answer,
    }

    impl Runs for FixedRun {
        fn world(&mut self) -> &mut World {
            &mut self.world
        }
        fn run(&mut self, _: &mut Entry) -> Answer {
            self.answer
        }
    }

    /// `Runs::execute` (`CSSubActionHandler::Execute` 0x007A7300 -> `StoreProgress` 0x007A3130) stores 0.0 on
    /// mid-conjure failure and 1.0 on instant conjure completion.
    #[test]
    fn execute_stores_conjure_progress_on_failure_and_instant_done() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.progress_mut(c).unwrap().begin(SUBACTION_CONJURE, 0);
        w.progress_mut(c).unwrap().end(SUBACTION_CONJURE, 500, 1000, 0);
        assert!((w.progress(c).unwrap().value - 0.5).abs() < 1e-6);

        // Mid-conjure failure resets progress to 0.0.
        let mut runner = FixedRun {
            world: w,
            answer: Answer::Failed(-8),
        };
        let mut entry = Entry {
            spent_ms: 500,
            length_ms: 1000,
            ..Entry::giving_way(SubAction::Resume {
                kind: SUBACTION_CONJURE,
            })
        };
        assert_eq!(runner.execute(c, &mut entry), Answer::Failed(-8));
        assert_eq!(runner.world.progress(c).unwrap().value, 0.0);

        // Instant conjure completion (spent_ms == 0, length_ms == 0, Done) stores 1.0.
        runner.answer = Answer::Done;
        let mut instant = Entry::giving_way(SubAction::Resume {
            kind: SUBACTION_CONJURE,
        });
        assert_eq!(runner.execute(c, &mut instant), Answer::Done);
        assert_eq!(runner.world.progress(c).unwrap().value, 1.0);
    }
}
