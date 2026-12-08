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
use crate::game::swing::AttackOrder;
use crate::game::swing::carry_out::{AttackApproach, Strike, StrikeKind};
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
            Self::UseObject { target } => record.data.set_objects(vec![*target]),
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
            Self::ExecuteEffect { kept: Some(kept) } => *record = (**kept).clone(),
            Self::CountedDown { .. } => record.data.set_flags(vec![1]),
            // `AttackStart` (0x00742FD0): object 0 the target on each; the ranged approach's float 0 the range and
            // float 1 both spaces (0x00743110), the melee one's float 3 the attacker's space (0x007431B5); 50's int 1
            // the choice, 2 the shot (read by `AttackPrepare` 0x007A6150 at 0x007A61FE).
            Self::AttackApproach(step) => {
                record.data.set_objects(vec![step.order.target]);
                record.data.set_floats(match step.order.ranged {
                    Some(range) => vec![range, step.order.spaces],
                    None => vec![0.0, 0.0, 0.0, step.order.spaces],
                });
            }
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
            | Self::ExecuteEffect { kept: None }
            | Self::Drive
            | Self::BeginAgain { .. } => {}
        }
    }

    /// An attack's step read back from a save's record (`CurrentActionQueue::Read` 0x00747100), its order from the
    /// record's own data as [`Self::write`] wrote it; a blow set up (flag 0) comes back counting down what is left of
    /// it. The approach's countdown is armed again from the command's float 5, as its first run arms it (flag 0 written
    /// cleared, 0x00743C9F).
    fn read_attack(command: &CommandData, record: &Subaction) -> Option<Self> {
        use crate::game::commands::{SUBACTION_PENDING, SUBACTION_TURN_OBJECT};
        let target = record
            .data
            .objects()
            .first()
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID);
        let float = |i: usize| record.data.floats().get(i).copied().unwrap_or(0.0);
        let flag = record.data.is_flag_set(0);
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
            return Self::read_attack(command, record);
        }
        let object = record
            .data
            .objects()
            .first()
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID);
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
            SUBACTION_USE_OBJECT => Self::UseObject { target: object },
            SUBACTION_TALK => Self::Talk {
                target: object,
                waited: flag,
            },
            SUBACTION_INTERACT => Self::InteractWithObject(Interacting::read(record)),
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
    /// The step as a save writes it (`SubAction::Write` 0x00743C70: the type, the +4 byte, the time spent, the length,
    /// the data).
    pub(super) fn saved(&self, command: &CommandData) -> Subaction {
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
    pub(super) fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        Some(Self {
            action: SubAction::read(command, record)?,
            uninterruptible: record.flag,
            spent_ms: record.elapsed_ms,
            length_ms: record.length_ms,
        })
    }
}
