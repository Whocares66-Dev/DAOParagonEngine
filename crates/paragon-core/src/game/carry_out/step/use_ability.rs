//! A use of an ability as steps of its command (`Commands::UseAbilityStart` 0x00743F50, `UseAbilityPending` 0x007A83F0,
//! `Conjure` 0x007A66A0, `UseAbility` 0x007A7440). Its end (`Commands::UseAbilityEnd` 0x00746BA0) is the command's
//! end's (`crate::world::World::complete`).
//!
//! For the game: a creature told to use an ability walks into range, turns, asks the scripts, conjures and casts; the
//! rule of each step is the use's ([`crate::game::cast::use_ability::Casting`]). In order: the command's start checks
//! the use and puts its approach, turn and pending step on the list ([`use_start`]); each run of a step asks the
//! caster's body through the host's use questions, hands the use's state on to the steps behind it, and after an
//! allowed pending step puts the conjure and the use behind it ([`run`]).

use crate::game::carry_out::step::approach_ranged::ApproachRanged;
use crate::game::carry_out::step::move_to_location::MoveToLocation;
use crate::game::carry_out::step::use_object::ApproachMelee;
use crate::game::carry_out::step::{CommandHost, StepCx};
use crate::game::carry_out::sub_actions::{Answer, DrawOn, Entry, SubAction};
use crate::game::cast::use_ability::{CastPhase, Casting, UseAbility, UseStep};
use crate::game::commands::{CommandData, SUBACTION_ANIMATION};

/// `Commands::UseAbilityStart` (0x00743F50) for the creature's command: the use's checks, then its steps on the list
/// ([`UseAbility::started`]); a use refused adds none and ends with success at the next step ([`Casting::begin`]).
pub(super) fn use_start<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now, ms) = (cx.object, cx.now, cx.update_ms);
    let mut casting = None;
    host.using(cx.game, now, ms, &mut |game, caster| {
        casting = Casting::begin(game, caster, object, command);
    });
    let Some(casting) = casting else { return };
    let steps = use_approach(&casting)
        .map(Entry::giving_way)
        .into_iter()
        .chain(UseAbility::started(casting.clone()));
    if let Some(o) = cx.game.world.orders_mut(object)
        && let Some(current) = o.current.as_mut().filter(|c| c.id == command.id)
    {
        // SetAbilityResult reads object 1 of the live command. Bind a tag lookup once,
        // before pending can reserve the item or a script can end the command.
        if casting.item != crate::scripting::value::OBJECT_INVALID {
            current.set_object(1, casting.item);
        }
        for step in steps {
            o.sub_actions.push(step);
        }
    }
}

/// The use's approach `Commands::UseAbilityStart` (0x00743F50) puts first, where the use moves to another object or a
/// point ([`crate::game::combat::ability::use_moves`]): the walks' own, flag 1 set, int 2 the use's stance (0 leaves the
/// weapons, 1 draws, 2 sheathes: `GetAbilityAutoDraw`) and float 5 the command's. A Range 0 use at an object walks to
/// its place on the target's melee ring or its spot (sub-action 4, [`ApproachMelee`]); at a point to within its reach
/// of it (14, [`MoveToLocation`]); else to within its reach of the target (15, [`ApproachRanged`], flag 13 a body's
/// leave). A ranged use whose row has a Projectile sets flag 7, its sight. None for a use at the caster.
pub(crate) fn use_approach(casting: &Casting) -> Option<SubAction> {
    let reach = casting.reach.filter(|_| casting.moves.approach)?;
    let mode = casting.weapon_mode();
    let sight = casting.row.range != 0 && casting.row.approach_sight;
    Some(if casting.melee {
        SubAction::ApproachMelee(ApproachMelee::new(casting.target, casting.timeout, mode))
    } else if casting.target == crate::scripting::value::OBJECT_INVALID {
        SubAction::MoveToLocation(MoveToLocation {
            sight,
            ..MoveToLocation::new(Some(casting.point), (reach, 0.0), mode)
        })
    } else {
        SubAction::ApproachRanged(ApproachRanged {
            mode,
            timeout: casting.timeout,
            sight,
            ..ApproachRanged::new(casting.target, (reach, 0.0), casting.row.approach_allows_dead())
        })
    })
}

/// One run of a use's step by its kind, its questions of the body asked of the host's use side
/// ([`CommandHost::using`]); its state handed on to the steps behind it, and the conjure and the use put behind an
/// allowed pending step ([`UseAbility::queued_by_pending`]).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, entry: &mut Entry) -> Answer {
    let SubAction::Use(step) = &mut entry.action else {
        unreachable!()
    };
    let starting_cast = step.step == UseStep::Cast
        && matches!(
            step.casting.phase,
            CastPhase::Approach | CastPhase::Conjure { .. } | CastPhase::Stance { .. }
        );
    let (object, now, ms) = (cx.object, cx.now, cx.update_ms);
    let mut answer = Answer::GoingOn;
    host.using(cx.game, now, ms, &mut |game, caster| {
        let casting = &mut step.casting;
        answer = match step.step {
            UseStep::Turn => casting.turn_run(game, caster, object),
            UseStep::Pending => casting.pending_run(game, caster, object),
            UseStep::Conjure => casting.conjure_run(game.world, game.tables, caster, object, &mut entry.length_ms),
            UseStep::Cast => casting.cast_run(game, caster, object).0,
        };
    });
    if let Some(o) = cx.game.world.orders_mut(object) {
        o.sub_actions.hand_on_use(&step.casting);
        if step.step == UseStep::Pending && answer == Answer::Done {
            for queued in UseAbility::queued_by_pending(step.casting.clone()) {
                o.sub_actions.push(queued);
            }
        }
    }
    if starting_cast && answer == Answer::GoingOn {
        continue_cast(cx, entry);
    }
    answer
}

/// UseAbility (0x007A7440) returns after CAST_START. Keep the live clip's impact
/// schedule, but start a fresh timed record for the play (37), or for the draw
/// (48) which SetWeaponState places before it. A save must never restart step 8.
fn continue_cast(cx: &mut StepCx<'_, '_>, entry: &mut Entry) {
    let SubAction::Use(step) = &mut entry.action else {
        unreachable!()
    };
    let cast = &step.casting;
    let (CastPhase::Stance { until } | CastPhase::Cast { until, .. } | CastPhase::Aimed { until, .. }) = cast.phase
    else {
        return;
    };
    let stance = matches!(cast.phase, CastPhase::Stance { .. });
    // A direct impact can leave only the draw running. It has no cast clip.
    if stance || (cast.row.cast_anim == 0 && matches!(cast.phase, CastPhase::Cast { .. })) {
        let drawn = cast.stance == Some(true);
        let draw = SubAction::DrawOrSheathe {
            begun: true,
            on: if drawn { DrawOn::Draw } else { DrawOn::Command },
        };
        let mut play = std::mem::replace(&mut entry.action, draw);
        if stance && let Some(o) = cx.game.world.orders_mut(cx.object) {
            if let SubAction::Use(step) = &mut play {
                step.casting.phase = CastPhase::Stance { until: cx.now };
            }
            o.sub_actions.push(Entry::new(play, true));
        }
        entry.record = Default::default();
        entry.record.data.set_int(0, i32::from(drawn));
    } else {
        entry.record = Default::default();
    }
    entry.spent_ms = 0;
    entry.length_ms = ((until - cx.now) * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
}

/// Resume the saved step without calling UseAbilityStart. Its checks and visual effect have already run.
pub(super) fn resume(cx: &mut StepCx<'_, '_>, entry: &mut Entry, kind: u32) -> bool {
    let step = match kind {
        SUBACTION_ANIMATION => UseStep::Cast,
        _ => match UseStep::of(kind) {
            Some(step) => step,
            None => return false,
        },
    };
    let Some(command) = cx.game.world.under_way(cx.object).cloned() else {
        return false;
    };
    let empty = Default::default();
    let data = if kind == SUBACTION_ANIMATION {
        &empty
    } else {
        &entry.record.data
    };
    let Some(mut casting) = Casting::from_step(cx.game, cx.object, &command, data) else {
        return false;
    };
    let now = cx.now;
    if kind == crate::game::commands::SUBACTION_CAST {
        casting.aim_fire = cx
            .game
            .world
            .orders_mut(cx.object)
            .is_some_and(|o| o.sub_actions.take_queued_aim());
    }
    if kind == SUBACTION_ANIMATION {
        // An unstarted 37 behind a saved draw proceeds straight to the cast clip.
        casting.row.cast_anim = entry
            .record
            .data
            .ints()
            .first()
            .copied()
            .unwrap_or(casting.row.cast_anim);
        casting.phase = CastPhase::Stance { until: now };
    } else if step == UseStep::Conjure && entry.record.data.is_flag_set(0) {
        let from = now - entry.spent_ms as f32 / crate::ai::ai_slice::MS_PER_SECOND;
        casting.phase = CastPhase::Conjure {
            from,
            until: from + entry.length_ms as f32 / crate::ai::ai_slice::MS_PER_SECOND,
            loop_from: None,
        };
    }
    entry.action = SubAction::Use(Box::new(UseAbility { step, casting }));
    true
}
