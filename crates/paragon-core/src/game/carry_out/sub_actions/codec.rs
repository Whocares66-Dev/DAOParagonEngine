//! Save/load serialization of sub-actions (`SubAction::Write` 0x00743C70, `CurrentActionQueue::Read` 0x00747100).

use super::{
    DrawOn, Entry, SUBACTION_APPLY_TREE, SUBACTION_DRAW_OR_SHEATHE, SUBACTION_DRIVE, SUBACTION_FLY, SUBACTION_INTERACT,
    SUBACTION_JUMP_TO_LOCATION, SUBACTION_JUMP_TO_OBJECT, SUBACTION_SWITCH_WEAPON_SET, SUBACTION_TALK,
    SUBACTION_USE_OBJECT, SubAction,
};
use crate::game::carry_out::step::approach_ranged::ApproachRanged;
use crate::game::carry_out::step::move_to_location::MoveToLocation;
use crate::game::carry_out::step::move_to_points::PointsWalk;
use crate::game::carry_out::step::play_animation::{PlayAddedBy, PlayAnimationStep};
use crate::game::carry_out::step::turn::{Toward, Turning};
use crate::game::carry_out::step::use_object::ApproachMelee;
use crate::game::cast::use_ability::{CastPhase, UseStep};
use crate::game::commands::animation::PlayingAnimation;
use crate::game::commands::{
    ATTACK, CommandData, FLAG_PLAYER, FLAG_REGOAL, FLAG_RUN, MOVE_TO_LOCATION, MOVE_TO_OBJECT, SUBACTION_AIM_WAIT,
    SUBACTION_ANIMATION, SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT,
    SUBACTION_EXECUTE_EFFECT, SUBACTION_WAIT, Subaction,
};
use crate::game::data_arrays::{DataArrays, Object, Text};
use crate::game::swing::carry_out::{Strike, StrikeKind};
use crate::game::swing::{AIM, AttackOrder, FIRE};
use crate::math::Vec3;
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
                data.set_int(0, ATTACK);
                data.set_int(1, i32::from(order.ranged.is_some()) * ATTACK_SHOT_CHOICE);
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
                    data.set_flag(3, 1);
                    data.set_int(0, cast.row.cast_anim);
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
            | Self::AimWait
            | Self::Fly
            | Self::JumpToObject
            | Self::JumpToLocation
            | Self::ExecuteEffect { kept: None, .. }
            | Self::Drive
            | Self::InteractWithObject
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
                walk.walk.run = Some(false);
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
            SUBACTION_AIM_WAIT => Self::AimWait,
            SUBACTION_WAIT => Self::Wait { ms: int(0) },
            SUBACTION_DRAW_OR_SHEATHE => Self::DrawOrSheathe {
                begun: flag,
                on: if command.kind == crate::game::commands::SWITCH_WEAPON_SETS {
                    DrawOn::Draw
                } else {
                    DrawOn::Command
                },
            },
            SUBACTION_APPROACH_POINT => {
                let mut step = MoveToLocation::read(record);
                // Native steps have their own goal and gait. Early Paragon saves omitted
                // vector 0 on a point move and kept both values on the command.
                if command.kind == MOVE_TO_LOCATION && step.place.is_some() {
                    step.walk.run = Some(record.data.is_flag_set(FLAG_RUN));
                }
                Self::MoveToLocation(step)
            }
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
            SUBACTION_INTERACT => Self::InteractWithObject,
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
    pub(super) fn saved(&self, command: &CommandData, out: &mut Vec<Subaction>) {
        // A shot runs on one clock here. Native saves keep the remaining steps separately.
        if let SubAction::Use(step) = &self.action
            && let CastPhase::Aimed { wait, until, .. } = step.casting.phase
        {
            self.save_shot(out, step.casting.target, step.casting.vector, Some((wait, until)));
            return;
        }
        if let SubAction::Strike(strike) = &self.action
            && let Some(swing) = &strike.swing
            && let Some(wait) = swing.aim_wait
        {
            self.save_shot(out, strike.order.target, Vec3::ZERO, Some((wait, swing.until)));
            return;
        }
        let mut record = self.record.clone();
        record.kind = self.action.number();
        record.flag = self.uninterruptible;
        record.elapsed_ms = self.spent_ms;
        record.length_ms = self.length_ms;
        if self.write_payload {
            // MoveToLocationStart (0x007456DE) and MoveToObjectStart (0x0074703F)
            // copy the command. Other commands can build the same walks on separate data.
            let (copies_command, walk) = match &self.action {
                SubAction::MoveToLocation(step) => (command.kind == MOVE_TO_LOCATION, Some(&step.walk)),
                SubAction::ApproachMelee(step) => (command.kind == MOVE_TO_OBJECT, Some(&step.walk)),
                SubAction::ApproachRanged(step) => (command.kind == MOVE_TO_OBJECT, Some(&step.walk)),
                SubAction::MoveToMultiLocations(_) | SubAction::UseObject { .. } | SubAction::AttackPrepare(_) => {
                    (true, None)
                }
                SubAction::Use(step) => (step.step != UseStep::Turn && record.kind != SUBACTION_ANIMATION, None),
                _ => (false, None),
            };
            if self.record.kind == 0 && copies_command {
                record.data = command.to_saved().data;
            } else if let SubAction::MoveToLocation(step) = &self.action
                && copies_command
            {
                // Retargeting a loaded walk rejoins the order. Keep unrelated slots from the save.
                let data = &mut record.data;
                data.set_flag(FLAG_REGOAL, i32::from(command.flag(FLAG_REGOAL)));
                if step.place.is_none()
                    && let Some(&to) = command.vectors.first()
                {
                    data.set_vector(0, to);
                    data.set_vector(1, to);
                    data.set_flag(FLAG_PLAYER, i32::from(command.flag(FLAG_PLAYER)));
                    if command.flag(FLAG_PLAYER) {
                        let delay = crate::game::party::follow::MOVE_DELAY;
                        data.set_int(delay, command.int(delay));
                    }
                }
            }
            // AttackPrepare copies the forced result into Swing and ShotPending.
            if self.record.kind == 0
                && let SubAction::Strike(strike) = &self.action
                && matches!(strike.kind, StrikeKind::Swing | StrikeKind::Shot)
            {
                record.data.set_int(2, command.int(0));
            }
            self.action.encode_payload(&mut record.data);
            if let Some(walk) = walk {
                record.data.set_flag(FLAG_RUN, i32::from(walk.run_requested(command)));
            }
        }
        out.push(record.for_save());
        if let SubAction::Use(step) = &self.action
            && step.step == UseStep::Cast
            && step.casting.aim_fire
            && matches!(step.casting.phase, CastPhase::Approach | CastPhase::Conjure { .. })
        {
            self.save_shot(out, step.casting.target, step.casting.vector, None);
        }
    }

    /// QueueAimFireIfSeen (0x007A4DD0) queues Aim, AimWait and Fire. Only the current
    /// step has a running timer. A shot still behind a pending cast has none.
    fn save_shot(&self, out: &mut Vec<Subaction>, target: u32, point: Vec3, timing: Option<((f32, f32), f32)>) {
        let play = |row| {
            let mut record = Subaction {
                kind: SUBACTION_ANIMATION,
                flag: true,
                ..Default::default()
            };
            record.data.set_int(0, row);
            record
        };
        let mut wait = Subaction {
            kind: SUBACTION_AIM_WAIT,
            flag: true,
            ..Default::default()
        };
        wait.data.set_flag(0, 0);
        wait.data.set_object(0, target);
        wait.data.set_vector(0, point);
        let mut steps = [play(AIM), wait, play(FIRE)];
        let mut first = 0;
        if let Some(((from, to), until)) = timing {
            let length = self.length_ms.max(0);
            let remaining =
                |at: f32| (((until - at) * crate::ai::ai_slice::MS_PER_SECOND).round() as i32).clamp(0, length);
            let aim_end = length - remaining(from);
            let wait_end = length - remaining(to);
            let bounds = [0, aim_end, wait_end, length];
            first = usize::from(self.spent_ms >= aim_end) + usize::from(self.spent_ms >= wait_end);
            let active = &mut steps[first];
            active.elapsed_ms = self.spent_ms - bounds[first];
            active.length_ms = bounds[first + 1] - bounds[first];
            active.data.set_flag(0, 1);
            if active.kind == SUBACTION_ANIMATION {
                active.data.set_int(3, 0);
            }
        }
        out.extend(steps.into_iter().skip(first));
    }

    /// `SubAction::Read` (0x00744FC0). Keep the full record and decode its handler with
    /// [`SubAction::decode_payload`]. A missing handler fails at dispatch (0x007A7300).
    fn read(command: &CommandData, mut record: Subaction) -> Self {
        // Earlier Paragon saves kept only the partner on step 53.
        if record.kind == SUBACTION_INTERACT && record.data.ints().is_empty() {
            record.data = command.to_saved().data;
        }
        // Earlier Paragon saves put Drive's weapon mode and live input on the order
        // and left sub-action 16 empty. Migrate that layout once, at load.
        if record.kind == SUBACTION_DRIVE
            && command.kind == crate::game::commands::DRIVE
            && command.ints.len() > crate::ai::drive::MOVEMENT_MODE
            && record.data == DataArrays::default()
        {
            record.data = command.to_saved().data;
        }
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
