//! What a command under way is made of: the list of its sub-actions on its owner.
//!
//! For the game a command (wait, walk there, use that door, talk to her) is not one long action but a short list of
//! steps. When the owner's step starts a command, its kind's start puts the command's steps on the owner's list
//! ([`started`], the exe's start handlers through `CCObject::AddSubAction` 0x0073D4D0). Each later step of the owner runs
//! the list from its front with the step's milliseconds (the runner, [`crate::game::carry_out::step_commands`]): the
//! front's handler answers going on, done or a failure; a done one leaves the list and the next runs with the time left;
//! the command is over when the list is empty, and the owner's next step ends it with success. A handler may add steps
//! behind it (a flight's clip). A clear empties the list ([`SubActionList::release`]), and a soft clear asks the front's
//! byte whether it gives way ([`SubActionList::front_gives_way`]). A save writes the list as it stands
//! ([`SubActionList::saved`]) and a load reads it back ([`loaded`]); no start runs again.
//!
//! In order: the list ([`SubActionList`], the exe's `CurrentActionQueue` 0x00745AE0 less its command, which is
//! `Object::current`), one listed step ([`Entry`]: the exe's `SubAction` record 0x00742120), the kinds and what each keeps
//! ([`SubAction`]), a handler's answer ([`Answer`]), the runner ([`run_current_command`] over its owner's side,
//! [`Runs`]), the start table ([`started`]) and a load's list ([`loaded`]).
//!
//! Every command is its steps here, an attack's ([`crate::game::swing::carry_out`]) and a use of an ability's
//! ([`crate::game::cast::use_ability`]) too, run by the one runner.

use crate::game::carry_out::step::approach_ranged::{ApproachRanged, move_to_object_start};
use crate::game::carry_out::step::interact::{Interacting, interact_start};
use crate::game::carry_out::step::move_to_location::{MoveToLocation, move_to_location_start};
use crate::game::carry_out::step::move_to_points::{PointsWalk, move_to_points_start};
use crate::game::carry_out::step::play_animation::{PlayAddedBy, PlayAnimationStep};
use crate::game::carry_out::step::talk::start_conversation_start;
use crate::game::carry_out::step::turn::{Turning, turn_start};
use crate::game::carry_out::step::use_object::{ApproachMelee, use_object_start};
use crate::game::cast::use_ability::{Casting, UseAbility, UseStep};
use crate::game::commands::animation::PlayingAnimation;
use crate::game::commands::{
    CommandData, SHEATHING, SUBACTION_ANIMATION, SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT,
    SUBACTION_APPROACH_POINT, SUBACTION_CONJURE, SUBACTION_EXECUTE_EFFECT, SUBACTION_WAIT, Subaction, WAIT,
};
use crate::game::swing::AttackOrder;
use crate::game::swing::carry_out::{AttackApproach, Strike, StrikeKind};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::TreeOrder;
use crate::world::state::object::ObjectType;

/// One step of a command under way, by its kind (the exe's sub-action type, the index of its handler in
/// `CSSubActionHandler`'s table, 0x007AB8D0), with what its handler keeps between its runs (the exe's sub-action data).
#[derive(Clone, Debug)]
pub enum SubAction {
    /// Sub-action 36, `CSSubActionHandler::Wait` 0x007A20C0: holds the list for `ms` milliseconds of the owner's steps,
    /// counted from the step after its first run (its first run gives the entry its length). A save sees it as type 36,
    /// `ms` its int 0.
    Wait { ms: i32 },
    /// Sub-action 48, `CSSubActionHandler::DrawOrSheathe` 0x007A26E0: the body draws or sheathes (`CommandHost::sheathing`)
    /// at its first run (`begun` then set), on the data `on` names, and the step is done when its clip's time is out.
    DrawOrSheathe { begun: bool, on: DrawOn },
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
    /// Sub-action 37, `CSSubActionHandler::PlayAnimation` 0x007A4390: a clip shown for its time (a PlayAnimation's, a
    /// deathblow's cast, a flight's clip).
    PlayAnimation(Box<PlayAnimationStep>),
    /// Sub-action 5, `CSSubActionHandler::ApplyOrRemoveAnimationTree` 0x007A2110: a PlayAnimation's tree change.
    ApplyTree(TreeOrder),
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
    /// Sub-action 16, `CSSubActionHandler::Drive` 0x007A8C20: the keys' drive, which the steering carries out each frame
    /// and ends (`crate::ai::drive`).
    Drive,
    /// A swing (1), a shot (2), a side turn attack (13) or a conjure (7) that a load put back with its set-up done (flag
    /// 0 set): its handler then only counts what is left of its length down (`CSSubActionHandler::Swing` 0x007A87C0, the
    /// conjure's alike), its clip not played again and its impact lost, as the exe's (DAOLib dev/SAVES.md :98). `kind` is
    /// its type.
    CountedDown { kind: u32 },
    /// Sub-action 4 or 15 of an attack, its approach (`ApproachMelee` 0x007AA560, `ApproachRanged` 0x007AA200).
    AttackApproach(Box<AttackApproach>),
    /// Sub-action 50 of an attack, `CSSubActionHandler::AttackPrepare` 0x007A6150.
    AttackPrepare(AttackOrder),
    /// Sub-action 39 of an attack, its turn to the target (`TurnToObject` 0x007A69E0); `turning` its flag 0.
    AttackTurn { order: AttackOrder, turning: bool },
    /// Sub-action 1, 2 or 13 of an attack, its blow.
    Strike(Box<Strike>),
    /// A step of a use of an ability (4, 15 or 14; 39 or 40; 50; 7; 8).
    Use(Box<UseAbility>),
    /// A use of an ability a load put back with no conjure set up: its start runs again at its first run
    /// ([`crate::game::carry_out::step`]), as the use's state (its row, its conjure's timing and effect) is not in the
    /// save's records. `first` is the saved list's first type, which a save writes again.
    BeginAgain { first: u32 },
}

/// The data a draw or sheathe runs on: its command's own (a Sheathing's, `Commands::SheathingStart` 0x007429F0), or fresh
/// data asking a draw (a weapon switch's, int 0 of 1 at 0x00743631).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawOn {
    Command,
    Draw,
}

/// Sub-action 50's int 1 for a ranged weapon's attack, the shot (`AttackPrepare` 0x007A6150 compares it with 1 at
/// 0x007A61FE: 1 the turn and the shot, any other the melee blow).
const ATTACK_SHOT_CHOICE: i32 = 1;
/// Sub-action 48's type, the draw or sheathe (`PUSH 0x30` at 0x00742A9E).
pub const SUBACTION_DRAW_OR_SHEATHE: u32 = 48;
/// Sub-action 21's type, the use itself (`PUSH 0x15` at 0x00745A6C).
pub const SUBACTION_USE_OBJECT: u32 = 21;
/// Sub-action 12's type, the talk (`PUSH 0xC` at 0x007455F9).
pub const SUBACTION_TALK: u32 = 12;
/// Sub-action 53's type, the interaction's sync animation (`PUSH 0x35` at 0x007438F9).
pub const SUBACTION_INTERACT: u32 = 53;
/// Sub-action 5's type, a PlayAnimation's tree change (`AddSubAction(5, ..)` in `Commands::PlayAnimationStart` 0x00744870).
pub const SUBACTION_APPLY_TREE: u32 = 5;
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
            Self::InteractWithObject(_) => SUBACTION_INTERACT,
            Self::PlayAnimation(_) => SUBACTION_ANIMATION,
            Self::ApplyTree(_) => SUBACTION_APPLY_TREE,
            Self::Fly => SUBACTION_FLY,
            Self::JumpToObject => SUBACTION_JUMP_TO_OBJECT,
            Self::JumpToLocation => SUBACTION_JUMP_TO_LOCATION,
            Self::SwitchWeaponSet { .. } => SUBACTION_SWITCH_WEAPON_SET,
            Self::ExecuteEffect { .. } => SUBACTION_EXECUTE_EFFECT,
            Self::Drive => SUBACTION_DRIVE,
            Self::AttackApproach(step) => step.number(),
            Self::AttackPrepare(_) => crate::game::commands::SUBACTION_PENDING,
            Self::AttackTurn { .. } => crate::game::commands::SUBACTION_TURN_OBJECT,
            Self::Strike(strike) => strike.kind.number(),
            Self::Use(step) => step.number(),
            Self::CountedDown { kind } | Self::BeginAgain { first: kind } => *kind,
        }
    }

    /// The step's data as a save writes it (`SubAction::Write` 0x00743C70 then `CDataArrays::WriteToSave`): each kind's own
    /// fields at the indices its handler reads them from; the steps that read only their command's data have none.
    fn write(&self, command: &CommandData, record: &mut Subaction) {
        match self {
            Self::Wait { ms } => record.ints = vec![*ms],
            Self::DrawOrSheathe { begun, on } => {
                record.flags = vec![*begun];
                if *on == DrawOn::Draw {
                    record.ints = vec![crate::game::carry_out::step::sheathing::DRAW];
                }
            }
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
            Self::PlayAnimation(step) => step.playing.write(record),
            // `ApplyOrRemoveAnimationTree` (0x007A2110) reads the kind at int 1 and the name at string 0.
            Self::ApplyTree(TreeOrder::Apply { kind, name }) => {
                record.ints = vec![0, *kind];
                record.strings = vec![name.clone()];
            }
            Self::SwitchWeaponSet { set } => record.ints = vec![*set],
            Self::ExecuteEffect { kept: Some(kept) } => *record = (**kept).clone(),
            Self::CountedDown { .. } => record.flags = vec![true],
            // `AttackStart` (0x00742FD0): object 0 the target on each; the ranged approach's float 0 the range and float 1
            // both spaces (0x00743110), the melee one's float 3 the attacker's space (0x007431B5); 50's int 1 the choice,
            // 2 the shot (read by `AttackPrepare` 0x007A6150 at 0x007A61FE).
            Self::AttackApproach(step) => {
                record.objects = vec![step.order.target];
                record.floats = match step.order.ranged {
                    Some(range) => vec![range, step.order.spaces],
                    None => vec![0.0, 0.0, 0.0, step.order.spaces],
                };
            }
            Self::AttackPrepare(order) => {
                record.objects = vec![order.target];
                record.ints = vec![0, i32::from(order.ranged.is_some()) * ATTACK_SHOT_CHOICE];
                record.floats = order.ranged.map(|range| vec![range]).unwrap_or_default();
            }
            Self::AttackTurn { order, turning } => {
                record.objects = vec![order.target];
                record.flags = vec![*turning];
            }
            Self::Strike(strike) => {
                record.objects = vec![strike.order.target];
                record.flags = vec![strike.swing.is_some()];
            }
            // A use's step: object 0 its target, int 0 its ability, flag 0 set once the conjure or the use is set up.
            Self::Use(step) => {
                record.objects = vec![step.casting.target];
                record.ints = vec![step.casting.ability];
                record.flags = vec![match step.step {
                    crate::game::cast::use_ability::UseStep::Conjure => {
                        matches!(
                            step.casting.phase,
                            crate::game::cast::use_ability::CastPhase::Conjure { .. }
                        )
                    }
                    crate::game::cast::use_ability::UseStep::Cast => !matches!(
                        step.casting.phase,
                        crate::game::cast::use_ability::CastPhase::Approach
                            | crate::game::cast::use_ability::CastPhase::Conjure { .. }
                    ),
                    _ => false,
                }];
            }
            Self::ApplyTree(TreeOrder::WeaponTrees { .. })
            | Self::Fly
            | Self::JumpToObject
            | Self::JumpToLocation
            | Self::ExecuteEffect { kept: None }
            | Self::Drive
            | Self::BeginAgain { .. } => {}
        }
    }

    /// An attack's step read back from a save's record (`CurrentActionQueue::Read` 0x00747100), its order from the
    /// record's own data as [`Self::write`] wrote it; a blow set up (flag 0) comes back counting down what is left of it.
    /// The approach's countdown is armed again from the command's float 5, as its first run arms it (flag 0 written
    /// cleared, 0x00743C9F).
    fn read_attack(command: &CommandData, record: &Subaction) -> Option<Self> {
        use crate::game::commands::{SUBACTION_PENDING, SUBACTION_TURN_OBJECT};
        let target = record
            .objects
            .first()
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID);
        let float = |i: usize| record.floats.get(i).copied().unwrap_or(0.0);
        let flag = record.flags.first().copied().unwrap_or(false);
        let order = |ranged: Option<f32>, spaces: f32| AttackOrder { target, ranged, spaces };
        Some(match record.kind {
            SUBACTION_APPROACH_MELEE | SUBACTION_APPROACH_OBJECT => {
                let order = if record.kind == SUBACTION_APPROACH_OBJECT {
                    order(Some(float(0)), float(1))
                } else {
                    order(None, float(3))
                };
                Self::AttackApproach(Box::new(AttackApproach {
                    order,
                    approach: crate::game::approach::Approach::new(
                        0.0,
                        crate::game::approach::approach_timeout(command),
                    ),
                }))
            }
            SUBACTION_PENDING => {
                let ranged = record.ints.get(1).copied() == Some(ATTACK_SHOT_CHOICE);
                Self::AttackPrepare(order(ranged.then(|| float(0)), 0.0))
            }
            SUBACTION_TURN_OBJECT => Self::AttackTurn {
                order: order(None, 0.0),
                turning: flag,
            },
            SUBACTION_DRAW_OR_SHEATHE => Self::DrawOrSheathe {
                begun: flag,
                on: DrawOn::Draw,
            },
            kind => {
                let kind = StrikeKind::of(kind)?;
                if flag {
                    return Some(Self::CountedDown { kind: kind.number() });
                }
                let ranged = (kind == StrikeKind::Shot).then_some(0.0);
                Self::Strike(Box::new(Strike {
                    kind,
                    order: order(ranged, 0.0),
                    swing: None,
                }))
            }
        })
    }

    /// A step read back from a save's record of `kind` for `command` (`CurrentActionQueue::Read` 0x00747100 appends it
    /// as saved, no start run); none for a type this list has no handler of.
    fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        if command.kind == crate::game::commands::ATTACK {
            return Self::read_attack(command, record);
        }
        let object = record
            .objects
            .first()
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID);
        let flag = record.flags.first().copied().unwrap_or(false);
        let int = |i: usize| record.ints.get(i).copied().unwrap_or(0);
        Some(match record.kind {
            SUBACTION_WAIT => Self::Wait { ms: int(0) },
            SUBACTION_DRAW_OR_SHEATHE => Self::DrawOrSheathe {
                begun: flag,
                on: if command.kind == crate::game::commands::SWITCH_WEAPON_SETS {
                    DrawOn::Draw
                } else {
                    DrawOn::Command
                },
            },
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
            SUBACTION_ANIMATION => Self::PlayAnimation(Box::new(PlayAnimationStep::read(record, added_by(command)))),
            SUBACTION_APPLY_TREE => Self::ApplyTree(TreeOrder::Apply {
                kind: int(1),
                name: record.strings.first().cloned().unwrap_or_default(),
            }),
            SUBACTION_FLY => Self::Fly,
            SUBACTION_JUMP_TO_OBJECT => Self::JumpToObject,
            SUBACTION_JUMP_TO_LOCATION => Self::JumpToLocation,
            SUBACTION_SWITCH_WEAPON_SET => Self::SwitchWeaponSet { set: int(0) },
            SUBACTION_EXECUTE_EFFECT => Self::ExecuteEffect {
                kept: Some(Box::new(record.clone())),
            },
            SUBACTION_DRIVE => Self::Drive,
            kind => Self::Turn(Turning::read(kind, record)?),
        })
    }
}

/// What added a play of `command`'s list, by its kind: a deathblow's cast, a flight's clip, else a PlayAnimation's own.
fn added_by(command: &CommandData) -> PlayAddedBy {
    match command.kind {
        crate::game::commands::DEATHBLOW => PlayAddedBy::Deathblow,
        crate::game::commands::FLY => PlayAddedBy::Flight,
        _ => PlayAddedBy::Command,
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
    /// Any other number: the command ends in this step with it as its result (the scripts' COMMAND_FAILED_* values, and
    /// COMMAND_LOOPING, 2).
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

    /// A list of one step of that byte which goes on until something else ends it (a drive's): a command under way, for
    /// a test that makes the command current itself.
    #[cfg(test)]
    pub(crate) fn under_way(uninterruptible: bool) -> Self {
        Self::of(vec![Entry::new(SubAction::Drive, uninterruptible)])
    }

    /// The steps waiting, to be changed by a test that sets a step's state itself.
    #[cfg(test)]
    pub(crate) fn entries_mut(&mut self) -> &mut [Entry] {
        &mut self.entries
    }

    /// The approach countdown of an attack's or a use's approach on the list ticked by the creature's update
    /// (`CCCreature::TickApproachTimer` 0x006A2D10, the creature's +0xCEC that the approach under way armed).
    pub fn tick_approach(&mut self, update_ms: f32) {
        for entry in &mut self.entries {
            match &mut entry.action {
                SubAction::AttackApproach(step) => step.approach.tick_in_update(update_ms),
                SubAction::Use(step) if step.step == UseStep::Approach => {
                    step.casting.approach.tick_in_update(update_ms);
                }
                _ => {}
            }
        }
    }

    /// The ability a use on the list is conjuring now (its conjure the front step, set up): what `CanUseAbility`'s last
    /// test asks (395779, "Ability is being cast"; DAOLib dev/ABILITIES.md, "Why an ability is greyed").
    pub fn conjuring(&self) -> Option<i32> {
        match &self.entries.first()?.action {
            SubAction::Use(step) if step.step == UseStep::Conjure => step.casting.conjuring(),
            _ => None,
        }
    }

    /// The target and the hands' records of the melee swing the front step plays (sub-action 1 set up, `IsConjuring` 1
    /// as `PlayMissEvadeReaction` 0x006AAE20 asks it at 0x006AAEE4), none in any other step.
    pub fn swinging(&self) -> Option<(u32, &crate::game::combat::attack::combat_data::Swing)> {
        match &self.entries.first()?.action {
            SubAction::Strike(strike) if strike.kind == StrikeKind::Swing => {
                strike.swing.as_ref().map(|s| (strike.order.target, &s.swing))
            }
            _ => None,
        }
    }

    /// A use's state handed on to its steps waiting behind the one that ran, which go on from where it left it.
    pub fn hand_on_use(&mut self, casting: Casting) {
        for entry in &mut self.entries {
            if let SubAction::Use(step) = &mut entry.action {
                step.casting = casting;
            }
        }
    }

    /// The step that answered going on put back at the front.
    pub fn put_back(&mut self, entry: Entry) {
        self.entries.insert(0, entry);
    }

    /// A step added at the back by a handler or a start that needs the body (`LinkSubAction` with its front flag clear:
    /// `AddSubAction(.., 0, ..)`), behind any step already waiting.
    pub fn push(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    /// The list as a save writes it for its command (`SubAction::Write` 0x00743C70 for each, in order).
    pub fn saved(&self, command: &CommandData) -> Vec<Subaction> {
        self.entries.iter().map(|e| e.saved(command)).collect()
    }

    /// The record a load put back for an effect's pose under way (sub-action 51's), which a save writes again while the
    /// same effect shows (`crate::game::effects::animation::executing_effect_subactions`).
    pub fn kept_effect(&self) -> Option<&Subaction> {
        self.entries.iter().find_map(|e| match &e.action {
            SubAction::ExecuteEffect { kept } => kept.as_deref(),
            _ => None,
        })
    }

    /// Whether a play is set up on the list (sub-action 37 past its first run): its clips are the creature's already.
    pub fn plays_animation(&self) -> bool {
        self.entries
            .iter()
            .any(|e| matches!(&e.action, SubAction::PlayAnimation(step) if step.playing.phase().is_some()))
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
/// - a PlayAnimation, its play with its tree change before or after it ([`play_animation_start`]);
/// - a flight, its choice of clip (`Commands::FlyStart` 0x00742C30: 47 with byte 0);
/// - a jump, its jump (`JumpToObjectStart` 0x007426D0, `JumpToLocationStart` 0x00742770: 32 or 33 with byte 0);
/// - a weapon switch, the switch and the draw that follows it ([`switch_weapon_sets_start`]);
/// - an ExecuteEffect, its pose (`Commands::ExecuteEffectStart` 0x00742B70: 51 with byte 0);
/// - a drive, the keys' drive (`Commands::DriveStart` 0x00745870: 16 with byte 0);
/// - a deathblow, an attack and a use of an ability nothing here: their starts read the owner's body or the scripts'
///   functions (a deathblow's figures and generator; an attack's weapon and spaces, `Commands::AttackStart` 0x00742FD0; a
///   use's checks and clip lengths, `Commands::UseAbilityStart` 0x00743F50) and add their steps themselves
///   (`crate::game::carry_out::step`);
/// - any other kind nothing (`Commands::DefaultStart` 0x007425A0 adds none, and the command ends with success).
pub fn started(world: &World, data: Option<&dyn Data>, object: u32, command: &CommandData) -> Vec<Entry> {
    use crate::game::commands::{
        DRIVE, EXECUTE_EFFECT, FLY, INTERACT, JUMP_TO_LOCATION, JUMP_TO_OBJECT, MOVE_TO_LOCATION, MOVE_TO_OBJECT,
        MOVE_TO_POINTS, PLAY_ANIMATION, START_CONVERSATION, SWITCH_WEAPON_SETS, TURN, USE_OBJECT,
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
        PLAY_ANIMATION => play_animation_start(command),
        FLY => vec![Entry::giving_way(SubAction::Fly)],
        JUMP_TO_OBJECT => vec![Entry::giving_way(SubAction::JumpToObject)],
        JUMP_TO_LOCATION => vec![Entry::giving_way(SubAction::JumpToLocation)],
        SWITCH_WEAPON_SETS => switch_weapon_sets_start(world, object, command),
        EXECUTE_EFFECT => vec![Entry::giving_way(SubAction::ExecuteEffect { kept: None })],
        DRIVE => vec![Entry::giving_way(SubAction::Drive)],
        _ => Vec::new(),
    }
}

/// `Commands::PlayAnimationStart` (0x00744870): the play (37 on the copy of the command's data it makes, byte 1 unless
/// the command's flag 7 is set: `GetFlag(7) == 0`, `SETZ` at 0x0074497B; the idle twitch sets flag 7, `UpdateIdleTwitch`
/// 0x006AB6E0), with the tree change the command carries (sub-action 5, byte 0) at the front for the kinds that put a
/// tree on and at the back for the kind that takes one off ([`crate::game::performing::animation_tree_order`]).
fn play_animation_start(command: &CommandData) -> Vec<Entry> {
    use crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG;
    let play = Entry::new(
        SubAction::PlayAnimation(Box::new(PlayAnimationStep::new(
            PlayingAnimation::new(command),
            PlayAddedBy::Command,
        ))),
        !command.flag(PLAY_INTERRUPTIBLE_FLAG),
    );
    match crate::game::performing::animation_tree_order(command) {
        Some((order, true)) => vec![Entry::giving_way(SubAction::ApplyTree(order)), play],
        Some((order, false)) => vec![play, Entry::giving_way(SubAction::ApplyTree(order))],
        None => vec![play],
    }
}

/// `Commands::SwitchWeaponSetsStart` (0x00743570): the switch (22 on fresh data whose int 0 is the command's, the set
/// after the active one where it has none, `PUSH 0x16` at 0x007435F2), then, where the weapons were drawn when the
/// command began (`CCCombatData::WeaponsDrawn`, CALL 0x00743601, read before either step runs), the draw (48 on fresh
/// data asking a draw, `PUSH 0x30` at 0x0074364B); both with byte 1 (`PUSH 0x1` at 0x007435EB and 0x00743644).
fn switch_weapon_sets_start(world: &World, object: u32, command: &CommandData) -> Vec<Entry> {
    /// `CommandSwitchWeaponSets`'s set when its int 0 is missing: the set after the active one
    /// (`ForScript_SwitchWeaponSet`'s -1).
    const NEXT_WEAPON_SET: i32 = -1;
    let set = command.ints.first().copied().unwrap_or(NEXT_WEAPON_SET);
    let drawn = world
        .get(object)
        .is_some_and(crate::world::creature::drawn_weapons::weapons_drawn);
    let mut steps = vec![Entry::new(SubAction::SwitchWeaponSet { set }, true)];
    if drawn {
        steps.push(Entry::new(
            SubAction::DrawOrSheathe {
                begun: false,
                on: DrawOn::Draw,
            },
            true,
        ));
    }
    steps
}

/// The list of a command under way put back by a load, from the sub-actions its save holds (`CurrentActionQueue::Read`
/// 0x00747100 appends each as saved and runs no start):
/// - a use of an ability whose conjure was set up before the save (flag 0 set) comes back as that step counting down
///   what is left of it ([`SubAction::CountedDown`]); any other comes back as a step that begins the use again
///   ([`SubAction::BeginAgain`]: the use's state is not in the records);
/// - any other command, an attack too, comes back with its steps as saved, each with its byte, time and data (the walks'
///   flag 0 a save writes cleared, so each walk is set up again from where its creature stands: `SubAction::Write`
///   0x00743C70 at 0x00743C9F; an attack's blow set up counting down what is left of it); a list with none of its steps
///   left begins the command's steps again where that needs no world (a wait, a sheathing), else is empty.
///
/// An empty saved list is an empty list: the command is done and ends at its owner's first step.
pub fn loaded(command: &CommandData, saved: Vec<Subaction>) -> Vec<Entry> {
    let Some(front) = saved.first() else {
        return Vec::new();
    };
    if command.kind == crate::game::commands::USE_ABILITY {
        let set_up = saved
            .iter()
            .find(|s| s.kind == SUBACTION_CONJURE && s.flags.first().copied().unwrap_or(false));
        return vec![match set_up {
            Some(s) => Entry {
                action: SubAction::CountedDown { kind: s.kind },
                uninterruptible: s.flag,
                spent_ms: s.elapsed_ms,
                length_ms: s.length_ms,
            },
            None => Entry::new(SubAction::BeginAgain { first: front.kind }, front.flag),
        }];
    }
    let steps: Vec<Entry> = saved.iter().filter_map(|record| Entry::read(command, record)).collect();
    if !steps.is_empty() {
        return steps;
    }
    match command.kind {
        SHEATHING => sheathing_steps(command),
        WAIT => vec![Entry::giving_way(SubAction::Wait {
            ms: command.get_integer(0),
        })],
        _ => Vec::new(),
    }
}

/// A Sheathing's two steps as its start adds them (`Commands::SheathingStart` 0x007429F0): the wait of the command's int 1
/// milliseconds (36, byte 0, `PUSH 0` at 0x00742A5C), then the draw or sheathe on its data (48, byte 1, `PUSH 0x1` at
/// 0x00742A99).
fn sheathing_steps(command: &CommandData) -> Vec<Entry> {
    vec![
        Entry::giving_way(SubAction::Wait {
            ms: command.ints.get(1).copied().unwrap_or(0),
        }),
        Entry::new(
            SubAction::DrawOrSheathe {
                begun: false,
                on: DrawOn::Command,
            },
            true,
        ),
    ]
}

/// Whether a command's start adds no step for this owner, so that the command is under way with an empty list and ends
/// with success at the owner's next step (`CSCommandHandler::Start` 0x00742DA0 ignores the start's answer; `StepCommands`
/// 0x0073D320 ends a command with an empty list): CommandEquipItem and CommandUnequipItem always (their start, 0x007421D0,
/// answers 1 and adds nothing); a move to an object that is not there (0x00746F00); and the starts that add their steps
/// only through the owner's creature cast (its slot +0x10), for an owner that is no creature: a move to a location
/// (0x00745630), through places (0x007457C0, `JZ` at 0x007457F7), to an object (0x00746F00), a conversation (0x007452A0,
/// `JZ 0x00745606` at 0x00745309), a fly (0x00742C30), a sheathing (0x007429F0), a weapon switch (0x00743570), an
/// ExecuteEffect (0x00742B70), a drive (0x00745870), an attack (0x00742FD0, at 0x00743006) and a use of an ability
/// (0x00743F50, its creature cast tested with its caster's death before anything is added).
pub fn adds_nothing(world: &World, object: u32, command: &CommandData) -> bool {
    use crate::game::commands::{
        ATTACK, DRIVE, EQUIP_ITEM, EXECUTE_EFFECT, FLY, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS,
        START_CONVERSATION, SWITCH_WEAPON_SETS, UNEQUIP_ITEM, USE_ABILITY,
    };
    let creature = world.get(object).is_some_and(|o| o.kind == ObjectType::Creature);
    match command.kind {
        EQUIP_ITEM | UNEQUIP_ITEM => true,
        MOVE_TO_OBJECT => !creature || command.objects.first().is_none_or(|&t| world.get(t).is_none()),
        MOVE_TO_LOCATION | START_CONVERSATION | MOVE_TO_POINTS | FLY | SHEATHING | SWITCH_WEAPON_SETS
        | EXECUTE_EFFECT | DRIVE | ATTACK | USE_ABILITY => !creature,
        _ => false,
    }
}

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
        Entry::new(
            SubAction::DrawOrSheathe {
                begun: false,
                on: DrawOn::Command,
            },
            true,
        )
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
    /// to a listener not there its talk alone (0x007452A0), an attack adding nothing here, a weapon switch's first step not giving way, an
    /// equip adding nothing, a script's play keeping its byte (0x00744870), a flight's, a jump's and an effect's pose's
    /// first step giving way (0x00742C30, 0x007426D0, 0x00742770, 0x00742B70), a deathblow adding nothing here. Every walk
    /// and turn gives way to a soft clear.
    #[test]
    fn a_start_puts_its_commands_steps_on_the_list() {
        use crate::game::commands::{
            ATTACK, DEATHBLOW, EQUIP_ITEM, EXECUTE_EFFECT, FLY, JUMP_TO_LOCATION, JUMP_TO_OBJECT, MOVE_TO_LOCATION,
            MOVE_TO_OBJECT, PLAY_ANIMATION, START_CONVERSATION, SWITCH_WEAPON_SETS, TURN, USE_OBJECT,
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
            (
                "an attack, whose start with the functions adds its steps",
                of(ATTACK, vec![]),
                vec![],
            ),
            (
                "a weapon switch with nothing drawn",
                of(SWITCH_WEAPON_SETS, vec![]),
                vec![(22, true)],
            ),
            ("an equip", of(EQUIP_ITEM, vec![]), vec![]),
            (
                "a script's play",
                of(PLAY_ANIMATION, vec![5, 0, 0, 1]),
                vec![(37, true)],
            ),
            ("a flight", of(FLY, vec![]), vec![(47, false)]),
            ("a jump to an object", toward(JUMP_TO_OBJECT, other), vec![(32, false)]),
            ("a jump to a location", of(JUMP_TO_LOCATION, vec![]), vec![(33, false)]),
            ("an effect's pose", of(EXECUTE_EFFECT, vec![]), vec![(51, false)]),
            (
                "a deathblow, whose start with the body adds its cast",
                toward(DEATHBLOW, other),
                vec![],
            ),
        ];
        for (name, command, expected) in cases {
            assert_eq!(steps(&command), expected, "{name}");
        }
    }

    /// `Commands::SwitchWeaponSetsStart` (0x00743570) with the weapons drawn as it begins (`WeaponsDrawn` at 0x00743601):
    /// the switch to the command's set (22) and the draw on fresh data (48, int 0 of 1), both with byte 1; saved and read
    /// back, the draw is still the switch's draw.
    #[test]
    fn a_switch_with_weapons_drawn_switches_then_draws_and_saves_as_both() {
        use crate::game::commands::SWITCH_WEAPON_SETS;
        let mut world = World::default();
        let hero = world.hero();
        let o = world.get_mut(hero).expect("the hero");
        o.kind = ObjectType::Creature;
        crate::world::creature::drawn_weapons::set_weapons_drawn(
            o,
            true,
            crate::world::creature::drawn_weapons::DrawnHand::Both,
        );
        let command = CommandData {
            kind: SWITCH_WEAPON_SETS,
            ints: vec![1],
            ..CommandData::default()
        };
        let steps = started(&world, None, hero, &command);
        assert!(matches!(steps[0].action, SubAction::SwitchWeaponSet { set: 1 }) && steps[0].uninterruptible);
        assert!(matches!(
            steps[1].action,
            SubAction::DrawOrSheathe {
                begun: false,
                on: DrawOn::Draw
            }
        ));
        let back = loaded(&command, SubActionList::of(steps).saved(&command));
        assert!(matches!(back[0].action, SubAction::SwitchWeaponSet { set: 1 }));
        assert!(matches!(
            back[1].action,
            SubAction::DrawOrSheathe { on: DrawOn::Draw, .. }
        ));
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
        let back = loaded(&command, list.saved(&command));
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

    /// An attack saved mid-way (`SubAction::Write` 0x00743C70, `CurrentActionQueue::Read` 0x00747100) comes back as its
    /// steps: its approach with its order read from its floats (a ranged one's range and both spaces, a melee one's own
    /// space at float 3), its preparation with its choice (int 1), its turn, and a blow set up counting down what is left
    /// of it, a blow not yet set up to be set up.
    #[test]
    fn an_attack_saved_mid_way_comes_back_as_its_steps() {
        use crate::game::commands::ATTACK;
        let command = CommandData {
            kind: ATTACK,
            ..CommandData::default()
        };
        let ranged = AttackOrder {
            target: 7,
            ranged: Some(20.0),
            spaces: 0.8,
        };
        let melee = AttackOrder {
            ranged: None,
            spaces: 0.35,
            ..ranged
        };
        let steps = vec![
            Entry::giving_way(SubAction::AttackApproach(Box::new(AttackApproach {
                order: ranged,
                approach: crate::game::approach::Approach::default(),
            }))),
            Entry::giving_way(SubAction::AttackApproach(Box::new(AttackApproach {
                order: melee,
                approach: crate::game::approach::Approach::default(),
            }))),
            Entry::giving_way(SubAction::AttackPrepare(ranged)),
            Entry::giving_way(SubAction::AttackTurn {
                order: melee,
                turning: true,
            }),
            Entry::new(
                SubAction::Strike(Box::new(Strike {
                    kind: StrikeKind::Swing,
                    order: melee,
                    swing: None,
                })),
                true,
            ),
        ];
        let back = loaded(&command, SubActionList::of(steps).saved(&command));
        let numbers: Vec<u32> = back.iter().map(|e| e.action.number()).collect();
        assert_eq!(numbers, [15, 4, 50, 39, 1]);
        let SubAction::AttackApproach(far) = &back[0].action else {
            panic!()
        };
        assert_eq!(far.order, ranged);
        let SubAction::AttackApproach(near) = &back[1].action else {
            panic!()
        };
        assert_eq!(near.order, melee);
        assert!(matches!(&back[2].action, SubAction::AttackPrepare(o) if o.ranged == Some(20.0) && o.target == 7));
        assert!(matches!(back[3].action, SubAction::AttackTurn { turning: true, .. }));
        assert!(back[4].uninterruptible);
    }

    /// `UseAbilityStart` (0x00743F50) adds the approach, the turn and the pending step with byte 0; `UseAbilityPending`
    /// (0x007A83F0) the conjure (7) and the use (8) with byte 1 (`AddSubAction(7, .., 0, 1, 0)`, `AddSubAction(8, .., 0, 1,
    /// 0)`): a soft clear ends a use walking, turning or waiting for COMMAND_PENDING, not one conjuring or casting. A row
    /// with an unreadable conjure column adds no pending step.
    #[test]
    fn a_use_gives_way_to_a_soft_clear_until_its_conjure() {
        let casting = Casting {
            command: 1,
            ability: 3,
            target: 7,
            point: crate::math::Vec3::ZERO,
            seen: crate::math::Vec3::ZERO,
            vector: crate::math::Vec3::ZERO,
            item: crate::scripting::value::OBJECT_INVALID,
            row: crate::game::combat::ability::AbilityRow::default(),
            reach: Some(1.0),
            melee: false,
            loop_anim: None,
            flight: None,
            stance: None,
            moves: crate::game::combat::ability::UseMoves {
                approach: true,
                turn: true,
            },
            conjure: 0.0,
            conjure_effect: 0,
            conjure_speed: 1.0,
            walked_off: false,
            turning: false,
            approach_begun: false,
            turn_begun: false,
            aim_fire: false,
            approach: crate::game::approach::Approach::default(),
            phase: crate::game::cast::use_ability::CastPhase::Approach,
            load: None,
            loaded: None,
            away: 0.0,
        };
        let bytes = |steps: &[Entry]| -> Vec<(u32, bool)> {
            steps.iter().map(|e| (e.action.number(), e.uninterruptible)).collect()
        };
        assert_eq!(
            bytes(&UseAbility::started(casting)),
            [(4, false), (39, false), (50, false)]
        );
        assert_eq!(bytes(&UseAbility::queued_by_pending(casting)), [(7, true), (8, true)]);
        let mut unread = casting;
        unread.row.conjure_unread = true;
        assert_eq!(bytes(&UseAbility::started(unread)), [(4, false), (39, false)]);
        let gives_way = |steps: Vec<Entry>| SubActionList::of(steps).front_gives_way();
        assert!(gives_way(UseAbility::started(casting)));
        assert!(!gives_way(UseAbility::queued_by_pending(casting).to_vec()));
    }
}
