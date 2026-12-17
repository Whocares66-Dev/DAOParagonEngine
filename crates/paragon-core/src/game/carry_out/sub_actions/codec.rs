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
use crate::game::carry_out::step::turn::{Toward, Turning};
use crate::game::carry_out::step::use_object::ApproachMelee;
use crate::game::cast::use_ability::{CastPhase, UseStep};
use crate::game::commands::animation::PlayingAnimation;
use crate::game::commands::{
    CommandData, SUBACTION_ANIMATION, SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT,
    SUBACTION_EXECUTE_EFFECT, SUBACTION_WAIT, Subaction,
};
use crate::game::data_arrays::{DataArrays, Object, Text};
use crate::game::swing::AttackOrder;
use crate::game::swing::carry_out::{Strike, StrikeKind};
use crate::world::properties::TreeOrder;

/// Sub-action 50's int 1 for a ranged weapon's attack, the shot (`AttackPrepare` 0x007A6150 compares it with 1 at
/// 0x007A61FE: 1 the turn and the shot, any other the melee blow).
const ATTACK_SHOT_CHOICE: i32 = 1;

impl SubAction {
    /// Part of `SubAction::Write` (0x00743C70). Update the handler's slots in place, including
    /// the movement and animation data supplied by their respective handlers.
    fn encode_payload(&self, data: &mut DataArrays) {
        match self {
            Self::Wait { ms } => data.set_int(0, *ms),
            Self::DrawOrSheathe { begun, on } => {
                data.set_flag(0, i32::from(*begun));
                if *on == DrawOn::Draw {
                    data.set_int(0, crate::game::carry_out::step::sheathing::DRAW);
                }
            }
            Self::MoveToLocation(step) => step.encode_location(data),
            Self::ApproachRanged(step) => step.encode_ranged(data),
            Self::ApproachMelee(step) => step.encode_melee(data),
            Self::MoveToMultiLocations(walk) => {
                walk.points.walk.encode_points(data, walk.points.mode);
            }
            Self::Turn(turning) => {
                match turning.toward {
                    Toward::Facing(v) | Toward::Point(v) => data.set_vector(0, v),
                    Toward::Object(o) => data.set_object(0, o),
                }
                data.set_flag(0, i32::from(turning.begun));
            }
            Self::UseObject { target, action } => {
                data.set_object(0, *target);
                data.set_int(0, *action);
            }
            Self::Talk { target, waited } => {
                data.set_object(0, *target);
                data.set_flag(0, i32::from(*waited));
            }
            Self::InteractWithObject(st) => data.set_object(0, st.partner),
            Self::PlayAnimation(step) => step.playing.encode_play(data),
            Self::ApplyTree(TreeOrder::Apply { kind, name }) => {
                data.set_int(1, *kind);
                data.set(Text::at(0), name.clone());
            }
            Self::RemoveTemporaryTrees | Self::CountedDown { .. } => data.set_flag(0, 1),
            Self::SwitchWeaponSet { set } => data.set_int(0, *set),
            Self::ExecuteEffect { kept: Some(kept), .. } => data.clone_from(&kept.data),
            Self::AttackPrepare(order) => {
                data.set_object(0, order.target);
                data.set_int(1, i32::from(order.ranged.is_some()) * ATTACK_SHOT_CHOICE);
                if let Some(range) = order.ranged {
                    data.set_float(0, range);
                }
            }
            Self::AttackTurn { order, turning } => {
                data.set_object(0, order.target);
                data.set_flag(0, i32::from(*turning));
            }
            Self::Strike(strike) => {
                data.set_object(0, strike.order.target);
                data.set_flag(0, i32::from(strike.swing.is_some()));
            }
            Self::Use(step) => {
                let cast = &step.casting;
                if step.number() == SUBACTION_ANIMATION {
                    // A new animation block, independent of the use's command data
                    // (0x007A7440). Only a cast row has the shortened duration flag.
                    let row = match cast.phase {
                        CastPhase::Aimed { fire_at: Some(_), .. } => crate::game::swing::AIM,
                        CastPhase::Aimed { .. } => crate::game::swing::FIRE,
                        _ => {
                            data.set_flag(3, 1);
                            cast.row.cast_anim
                        }
                    };
                    data.set_int(0, row);
                    if !matches!(cast.phase, CastPhase::Stance { .. }) {
                        data.set_int(3, 0);
                        data.set_flag(0, 1);
                    }
                    return;
                }
                if step.step == UseStep::Turn {
                    if cast.target == crate::scripting::value::OBJECT_INVALID {
                        data.set_vector(0, cast.point);
                    } else {
                        data.set_object(0, cast.target);
                    }
                    data.set_flag(0, i32::from(cast.turning));
                    return;
                }
                // UseAbilityStart (0x00743F50) copies this block to pending. Pending copies it
                // to both conjure and cast (0x007A86BD), with flag 1 selecting a direct impact.
                data.set_int(0, crate::game::commands::USE_ABILITY);
                data.set_int(1, cast.ability);
                data.set_int(2, crate::game::combat::ability::disabled_mask(cast.row.ability_type));
                if cast.row.conjure_anim != 0 {
                    data.set_int(3, cast.conjure_effect);
                    data.set_int(4, (cast.conjure * crate::ai::ai_slice::MS_PER_SECOND).round() as i32);
                    data.set_int(5, cast.row.conjure_anim);
                    data.set_float(0, cast.conjure_speed);
                }
                data.set_int(6, cast.weapon_mode());
                data.set_vector(0, cast.vector);
                data.set_object(0, cast.target);
                data.set_object(1, cast.item);
                if step.step == UseStep::Cast {
                    data.set_flag(1, i32::from(cast.row.flags & 1 == 0));
                }
                data.set_flag(
                    0,
                    i32::from(step.step == UseStep::Conjure && matches!(cast.phase, CastPhase::Conjure { .. })),
                );
            }
            Self::ApplyTree(TreeOrder::WeaponTrees { .. })
            | Self::Fly
            | Self::JumpToObject
            | Self::JumpToLocation
            | Self::ExecuteEffect { kept: None, .. }
            | Self::Drive
            | Self::Unsupported { .. }
            | Self::Resume { .. } => {}
        }
    }

    /// An attack's step read back from a save's record (`CurrentActionQueue::Read` 0x00747100), its order from the
    /// record's own data as [`Self::encode_payload`] wrote it; a blow set up (flag 0) comes back counting down what is left of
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

    /// Part of `SubAction::Read` (0x00744FC0). Decode handler state without modifying the saved record.
    fn decode_payload(command: &CommandData, record: &Subaction) -> Option<Self> {
        if command.kind == crate::game::commands::ATTACK
            && let Some(step) = Self::read_attack(record)
        {
            return Some(step);
        }
        // A use's own steps each as saved, its state made again at the first one's run; its approach is a walk's.
        if command.kind == crate::game::commands::USE_ABILITY {
            let begun = record.data.is_flag_set(0);
            // Older engine saves kept 8 after CAST_START. Only its timer can remain.
            if record.kind == crate::game::commands::SUBACTION_CAST && begun {
                return Some(Self::CountedDown { kind: record.kind });
            }
            if UseStep::of(record.kind).is_some()
                || (record.kind == SUBACTION_ANIMATION && !begun && record.data.is_flag_set(3))
            {
                return Some(Self::Resume { kind: record.kind });
            }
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
            SUBACTION_ANIMATION => Self::PlayAnimation(Box::new(PlayAnimationStep::new(
                PlayingAnimation::decode_play(&record.data),
                added_by(command),
            ))),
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
        crate::game::commands::USE_ABILITY => PlayAddedBy::Ability(command.int(0)),
        _ => PlayAddedBy::Command,
    }
}

/// `CurrentActionQueue::Read` (0x00747100). The owner restores the current command separately.
/// Decode every saved step in order with [`Entry::read`], without calling any command start.
pub fn loaded(command: &CommandData, saved: Vec<Subaction>) -> Vec<Entry> {
    saved.into_iter().map(|record| Entry::read(command, record)).collect()
}

impl Entry {
    /// `SubAction::Write` (0x00743C70). Keep both bytes and all four times independent.
    /// [`SubAction::encode_payload`] updates handler slots on the copy, then only the four
    /// walk types clear their setup flag for the next load.
    pub(super) fn saved(&self, command: &CommandData) -> Subaction {
        let mut record = self.record.clone();
        record.kind = self.action.number();
        record.flag = self.uninterruptible;
        record.elapsed_ms = self.spent_ms;
        record.length_ms = self.length_ms;
        if self.write_payload {
            if self.record.kind == 0
                && matches!(
                    &self.action,
                    SubAction::MoveToMultiLocations(_) | SubAction::UseObject { .. } | SubAction::Use(_)
                )
                && !matches!(&self.action, SubAction::Use(step) if step.step == UseStep::Turn || record.kind == SUBACTION_ANIMATION)
            {
                record.data = command.to_saved().data;
            }
            self.action.encode_payload(&mut record.data);
        }
        record.for_save()
    }

    /// `SubAction::Read` (0x00744FC0). Keep the full record and decode its handler with
    /// [`SubAction::decode_payload`]. A missing handler fails at dispatch (0x007A7300).
    fn read(command: &CommandData, record: Subaction) -> Self {
        let action =
            SubAction::decode_payload(command, &record).unwrap_or(SubAction::Unsupported { kind: record.kind });
        Self {
            action,
            uninterruptible: record.flag,
            spent_ms: record.elapsed_ms,
            length_ms: record.length_ms,
            write_payload: false,
            record,
        }
    }
}

impl Subaction {
    /// Part of `SubAction::Write` (0x00743C70). The writer temporarily clears flag 0
    /// (0x00743C9F..0x00743CB9) on the four walks. Apply this only to the saved copy.
    pub fn for_save(mut self) -> Self {
        if matches!(
            self.kind,
            SUBACTION_APPROACH_MELEE
                | SUBACTION_APPROACH_POINT
                | SUBACTION_APPROACH_OBJECT
                | crate::game::commands::SUBACTION_MOVE_POINTS
        ) {
            self.data.set_flag(0, 0);
        }
        self
    }
}
