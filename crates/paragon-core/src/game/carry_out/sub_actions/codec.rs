//! Save/load serialization of sub-actions (`SubAction::Write` 0x00743C70, `CurrentActionQueue::Read` 0x00747100).

use super::{
    Entry, SUBACTION_APPLY_TREE, SUBACTION_DRAW_OR_SHEATHE, SUBACTION_DRIVE, SUBACTION_FLY, SUBACTION_INTERACT,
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
            Self::Strike(strike) => data.set_object(0, strike.target),
            Self::Use(step) => {
                let cast = &step.casting;
                if step.number() == SUBACTION_ANIMATION {
                    // A new animation block, independent of the use's command data
                    // (0x007A7440). Only a cast row has the shortened duration flag.
                    data.set_flag(3, 1);
                    data.set_int(0, cast.row.cast_anim);
                    if !matches!(cast.phase, CastPhase::Stance) {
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
                    i32::from(step.step == UseStep::Conjure && matches!(cast.phase, CastPhase::Conjure)),
                );
            }
            Self::DrawOrSheathe { .. }
            | Self::ApplyTree(TreeOrder::WeaponTrees { .. })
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
            // The removal the swing's draw put at the back (0x007A26E0); no other sub-action 5 is on an attack's list.
            SUBACTION_APPLY_TREE if flag => Self::RemoveTemporaryTrees,
            kind => {
                let kind = StrikeKind::of(kind)?;
                if flag && kind != StrikeKind::Swing {
                    return Some(Self::CountedDown { kind: kind.number() });
                }
                Self::Strike(Strike { kind, target })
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
                // Native 48 is untimed. Paragon saves the host's ongoing draw here with a duration.
                begun: record.length_ms > 0,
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
    }

    /// `SubAction::Read` (0x00744FC0). Keep the full record and decode its handler with
    /// [`SubAction::decode_payload`]. A missing handler fails at dispatch (0x007A7300).
    fn read(command: &CommandData, mut record: Subaction) -> Self {
        // Earlier Paragon saves kept only a setup flag on 39's draw. Recover the original
        // request while it is still waiting. A timed draw must not start again.
        if record.kind == SUBACTION_DRAW_OR_SHEATHE
            && command.kind == crate::game::commands::SHEATHING
            && record.length_ms == 0
            && record.data.ints().is_empty()
            && record.data.flags() == [0]
        {
            record.data = command.to_saved().data;
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::carry_out::tests::{Bare, step_with_tables};
    use crate::game::combat::{combat_data::DrawnHand, combat_state::weapon_command};
    use crate::math::Vec3;
    use crate::test_support::{creature, set_health, world};
    use crate::world::World;

    fn living_owner() -> (World, u32) {
        let (mut world, area) = world();
        let owner = creature(&mut world, area, 0, Vec3::ZERO);
        set_health(&mut world, owner, 10.0);
        (world, owner)
    }

    /// LeaveCombat (0x006ABBF0) asks for a delayed sheathe with no skip flag.
    #[test]
    fn a_sheathe_saved_halfway_through_its_delay_runs_once_after_the_remaining_wait() {
        let (mut world, owner) = living_owner();
        world
            .creature_mut(owner)
            .unwrap()
            .combat
            .set_weapons_drawn(true, DrawnHand::Both);
        assert!(world.add_command(owner, weapon_command(false, || 0)));
        let mut body = Bare::default();
        step_with_tables(&mut world, &mut body, owner, 0.0, None);
        step_with_tables(&mut world, &mut body, owner, 0.5, None);
        assert!(body.drew.is_empty());
        let (queued, current, steps) = world.saved_commands(owner, &|_, _| None);
        let steps = steps.unwrap();
        assert_eq!((steps[0].elapsed_ms, steps[0].length_ms), (500, 1000));
        assert_eq!(steps[1].kind, SUBACTION_DRAW_OR_SHEATHE);
        assert_eq!(steps[1].data.ints(), [0, 1000]);
        assert!(steps[1].data.flags().is_empty());

        world.load_commands(owner, current.as_ref(), &queued, Some(steps));
        let mut body = Bare::default();
        step_with_tables(&mut world, &mut body, owner, 0.0, None);
        step_with_tables(&mut world, &mut body, owner, 0.4, None);
        assert!(body.drew.is_empty());
        step_with_tables(&mut world, &mut body, owner, 0.5, None);
        assert_eq!(body.drew.len(), 1);
        assert_eq!(body.drew[0].0.ints(), [0, 1000]);
        assert!(body.drew[0].0.flags().is_empty());
        step_with_tables(&mut world, &mut body, owner, 1.6, None);
        assert!(world.finished(owner));
        assert_eq!(body.drew.len(), 1);
    }

    #[test]
    fn a_switch_resumes_the_draw_request_instead_of_using_the_set_number() {
        let (mut world, owner) = living_owner();
        let switch = CommandData {
            kind: crate::game::commands::SWITCH_WEAPON_SETS,
            ints: vec![0],
            ..CommandData::default()
        };
        let mut draw = Subaction {
            kind: SUBACTION_DRAW_OR_SHEATHE,
            flag: true,
            ..Subaction::default()
        };
        draw.data.set_int(0, 1);
        assert!(world.restore_commands(owner, Some(switch), vec![], Some(vec![draw])));
        let mut body = Bare::default();
        step_with_tables(&mut world, &mut body, owner, 0.0, None);
        assert_eq!(body.drew.len(), 1);
        assert_eq!(body.drew[0].0.ints(), [1]);
        assert!(body.drew[0].0.flags().is_empty());
    }

    #[test]
    fn legacy_draws_recover_a_waiting_request_but_never_replay_a_timed_draw() {
        let (mut world, owner) = living_owner();
        let command = weapon_command(false, || 0);
        let mut draw = Subaction {
            kind: SUBACTION_DRAW_OR_SHEATHE,
            flag: true,
            ..Subaction::default()
        };
        draw.data.set_flag(0, 0);
        assert!(world.restore_commands(owner, Some(command.clone()), vec![], Some(vec![draw.clone()])));
        let mut body = Bare::default();
        step_with_tables(&mut world, &mut body, owner, 0.0, None);
        assert_eq!(body.drew.len(), 1);
        assert_eq!(body.drew[0].0.ints(), command.ints.as_slice());

        draw.data.set_flag(0, 1);
        draw.length_ms = 1000;
        draw.elapsed_ms = 750;
        assert!(world.restore_commands(owner, Some(command), vec![], Some(vec![draw])));
        let mut body = Bare::default();
        step_with_tables(&mut world, &mut body, owner, 0.0, None);
        assert!(!world.finished(owner));
        step_with_tables(&mut world, &mut body, owner, 0.25, None);
        assert!(world.finished(owner));
        assert!(body.drew.is_empty());
    }
}
