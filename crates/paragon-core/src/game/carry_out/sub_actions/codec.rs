//! Save/load serialization of sub-actions (`SubAction::Write` 0x00743C70, `CurrentActionQueue::Read` 0x00747100).

use super::{
    DrawOn, Entry, SUBACTION_APPLY_TREE, SUBACTION_DRAW_OR_SHEATHE, SUBACTION_DRIVE, SUBACTION_FLY, SUBACTION_INTERACT,
    SUBACTION_JUMP_TO_LOCATION, SUBACTION_JUMP_TO_OBJECT, SUBACTION_SWITCH_WEAPON_SET, SUBACTION_TALK,
    SUBACTION_USE_OBJECT, SubAction,
};
use crate::game::carry_out::step::approach_ranged::ApproachRanged;
use crate::game::carry_out::step::interact::Interacting;
use crate::game::carry_out::step::move_to_location::MoveToLocation;
use crate::game::carry_out::step::move_to_points::PointsWalk;
use crate::game::carry_out::step::play_animation::{PlayAddedBy, PlayAnimationStep};
use crate::game::carry_out::step::turn::Turning;
use crate::game::carry_out::step::use_object::ApproachMelee;
use crate::game::commands::{
    CommandData, SUBACTION_ANIMATION, SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT,
    SUBACTION_EXECUTE_EFFECT, SUBACTION_WAIT, Subaction,
};
use crate::game::data_arrays::Object;
use crate::game::swing::AttackOrder;
use crate::game::swing::carry_out::{Strike, StrikeKind};
use crate::world::properties::TreeOrder;

/// Sub-action 50's int 1 for a ranged weapon's attack, the shot (`AttackPrepare` 0x007A6150 compares it with 1 at
/// 0x007A61FE: 1 the turn and the shot, any other the melee blow).
const ATTACK_SHOT_CHOICE: i32 = 1;

impl SubAction {
    /// The step's data as a save writes it (`SubAction::Write` 0x00743C70 then `CDataArrays::WriteToSave`): each kind's
    /// own fields at the indices its handler reads them from; the steps that read only their command's data have none.
    pub(super) fn write(&self, command: &CommandData, record: &mut Subaction) {
        match self {
            Self::Wait { ms } => record.data.set_ints(vec![*ms]),
            Self::DrawOrSheathe { begun, on } => {
                record.data.set_flags(vec![i32::from(*begun)]);
                if *on == DrawOn::Draw {
                    record
                        .data
                        .set_ints(vec![crate::game::carry_out::step::sheathing::DRAW]);
                }
            }
            Self::MoveToLocation(step) => step.write(record),
            Self::ApproachRanged(step) => step.write(record),
            Self::ApproachMelee(step) => step.write(record),
            Self::MoveToMultiLocations(walk) => *record = walk.saved(command),
            Self::Turn(turning) => turning.write(record),
            Self::UseObject { target, action } => {
                record.data.set_objects(vec![*target]);
                record.data.set_ints(vec![*action]);
            }
            Self::Talk { target, waited } => {
                record.data.set_objects(vec![*target]);
                record.data.set_flags(vec![i32::from(*waited)]);
            }
            Self::InteractWithObject(st) => st.write(record),
            Self::PlayAnimation(step) => step.playing.write(record),
            // `ApplyOrRemoveAnimationTree` (0x007A2110) reads the kind at int 1 and the name at string 0.
            Self::ApplyTree(TreeOrder::Apply { kind, name }) => {
                record.data.set_ints(vec![0, *kind]);
                record.data.set_strings(vec![name.clone()]);
            }
            // Flag 0, the branch the handler takes (`GetFlag(0) == 1`, 0x007A2110), set by `DrawOrSheathe`
            // (0x007A26E0, `SetFlag(0, 1)`).
            Self::RemoveTemporaryTrees => record.data.set_flags(vec![1]),
            Self::SwitchWeaponSet { set } => record.data.set_ints(vec![*set]),
            Self::ExecuteEffect { kept: Some(kept), .. } => *record = (**kept).clone(),
            Self::CountedDown { .. } => record.data.set_flags(vec![1]),
            // `AttackStart` (0x00742FD0): object 0 the target; 50's int 1 the choice, 2 the shot (read by
            // `AttackPrepare` 0x007A6150 at 0x007A61FE).
            Self::AttackPrepare(order) => {
                record.data.set_objects(vec![order.target]);
                record
                    .data
                    .set_ints(vec![0, i32::from(order.ranged.is_some()) * ATTACK_SHOT_CHOICE]);
                record.data.set_floats(order.ranged.map_or_default(|range| vec![range]));
            }
            Self::AttackTurn { order, turning } => {
                record.data.set_objects(vec![order.target]);
                record.data.set_flags(vec![i32::from(*turning)]);
            }
            Self::Strike(strike) => {
                record.data.set_objects(vec![strike.order.target]);
                record.data.set_flags(vec![i32::from(strike.swing.is_some())]);
            }
            // A use's step: object 0 its target, int 0 its ability, flag 0 set once the conjure or the use is set up.
            Self::Use(step) => {
                record.data.set_objects(vec![step.casting.target]);
                record.data.set_ints(vec![step.casting.ability]);
                record.data.set_flags(vec![i32::from(match step.step {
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
                })]);
            }
            Self::ApplyTree(TreeOrder::WeaponTrees { .. })
            | Self::Fly
            | Self::JumpToObject
            | Self::JumpToLocation
            | Self::ExecuteEffect { kept: None, .. }
            | Self::Drive
            | Self::Resume { .. } => {}
        }
    }

    /// An attack's step read back from a save's record (`CurrentActionQueue::Read` 0x00747100), its order from the
    /// record's own data as [`Self::write`] wrote it; a blow set up (flag 0) comes back counting down what is left of
    /// it. The approach is the walks' own, a ranged one with no flag 1 (`AttackStart` 0x00742FD0 sets none on 15).
    fn read_attack(record: &Subaction) -> Option<Self> {
        use crate::game::commands::{SUBACTION_PENDING, SUBACTION_TURN_OBJECT};
        let target = record.data.get(Object::at(0));
        let float = |i: usize| record.data.floats().get(i).copied().unwrap_or(0.0);
        let flag = record.data.is_flag_set(0);
        let order = |ranged: Option<f32>, spaces: f32| AttackOrder { target, ranged, spaces };
        Some(match record.kind {
            SUBACTION_APPROACH_MELEE => Self::ApproachMelee(ApproachMelee::read(record)),
            SUBACTION_APPROACH_OBJECT => {
                let mut walk = ApproachRanged::read(record);
                walk.walk.no_run = true;
                Self::ApproachRanged(walk)
            }
            SUBACTION_PENDING => {
                let ranged = record.data.ints().get(1).copied() == Some(ATTACK_SHOT_CHOICE);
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
            // The removal the swing's draw put at the back (0x007A26E0); no other sub-action 5 is on an attack's list.
            SUBACTION_APPLY_TREE if flag => Self::RemoveTemporaryTrees,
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
    pub(super) fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        if command.kind == crate::game::commands::ATTACK {
            return Self::read_attack(record);
        }
        // A use's own steps each as saved, its state made again at the first one's run; its approach is a walk's.
        if command.kind == crate::game::commands::USE_ABILITY
            && crate::game::cast::use_ability::UseStep::of(record.kind).is_some()
        {
            return Some(Self::Resume { kind: record.kind });
        }
        let object = record.data.get(Object::at(0));
        let flag = record.data.is_flag_set(0);
        let int = |i: usize| record.data.ints().get(i).copied().unwrap_or(0);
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
            SUBACTION_USE_OBJECT => Self::UseObject {
                target: object,
                action: int(0),
            },
            SUBACTION_TALK => Self::Talk {
                target: object,
                waited: flag,
            },
            SUBACTION_INTERACT => Self::InteractWithObject(Interacting::new(object)),
            SUBACTION_ANIMATION => Self::PlayAnimation(Box::new(PlayAnimationStep::read(record, added_by(command)))),
            SUBACTION_APPLY_TREE if flag => Self::RemoveTemporaryTrees,
            SUBACTION_APPLY_TREE => Self::ApplyTree(TreeOrder::Apply {
                kind: int(1),
                name: record.data.strings().first().cloned().unwrap_or_default(),
            }),
            SUBACTION_FLY => Self::Fly,
            SUBACTION_JUMP_TO_OBJECT => Self::JumpToObject,
            SUBACTION_JUMP_TO_LOCATION => Self::JumpToLocation,
            SUBACTION_SWITCH_WEAPON_SET => Self::SwitchWeaponSet { set: int(0) },
            SUBACTION_EXECUTE_EFFECT => Self::ExecuteEffect {
                kept: Some(Box::new(record.clone())),
                loaded: true,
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

impl Entry {
    /// The step as a save writes it (`SubAction::Write` 0x00743C70, each field on its own): the type, the +4 byte, the
    /// time spent and the length the step keeps; the interruptable byte, the last time and the start delay as its
    /// record holds them; the data its record holds with what the step writes of its own over it, element by element.
    pub(super) fn saved(&self, command: &CommandData) -> Subaction {
        let mut written = Subaction::default();
        self.action.write(command, &mut written);
        let (kept, own) = (self.record.data.to_lists(), written.data.to_lists());
        let data = crate::game::data_arrays::Lists {
            ints: over(&kept.ints, own.ints),
            floats: over(&kept.floats, own.floats),
            flags: over(&kept.flags, own.flags),
            objects: over(&kept.objects, own.objects),
            strings: over(&kept.strings, own.strings),
            vectors: over(&kept.vectors, own.vectors),
            quaternions: over(&kept.quaternions, own.quaternions),
        };
        Subaction {
            kind: self.action.number(),
            flag: self.uninterruptible,
            elapsed_ms: self.spent_ms,
            length_ms: self.length_ms,
            data: data.into(),
            ..self.record.clone()
        }
    }

    /// The step a save's record holds (`CurrentActionQueue::Read` 0x00747100), its byte, time and record as saved.
    pub(super) fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        Some(Self {
            action: SubAction::read(command, record)?,
            uninterruptible: record.flag,
            spent_ms: record.elapsed_ms,
            length_ms: record.length_ms,
            record: record.clone(),
        })
    }
}

/// A list of a step's data as written: `own`, then what `kept` holds past it.
fn over<T: Clone>(kept: &[T], mut own: Vec<T>) -> Vec<T> {
    if kept.len() > own.len() {
        own.extend_from_slice(&kept[own.len()..]);
    }
    own
}
