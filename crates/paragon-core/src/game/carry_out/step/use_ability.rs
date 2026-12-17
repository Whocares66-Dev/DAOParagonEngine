//! A use of an ability as steps of its command (`Commands::UseAbilityStart` 0x00743F50, `UseAbilityPending` 0x007A83F0,
//! `Conjure` 0x007A66A0, `UseAbility` 0x007A7440), and its end on the caster's body (`Commands::UseAbilityEnd`
//! 0x00746BA0).
//!
//! For the game: a creature told to use an ability walks into range, turns, asks the scripts, conjures and casts; the
//! rule of each step is the use's ([`crate::game::cast::use_ability::Casting`]). In order: the command's start checks
//! the use and puts its approach, turn and pending step on the list ([`use_start`]); each run of a step asks the
//! caster's body through the host's use questions, hands the use's state on to the steps behind it, and after an
//! allowed pending step puts the conjure and the use behind it ([`run`]); a projectile launched goes to the host to
//! fly; at the end of a use that did not succeed, the body is handed back ([`use_end`]).

use crate::game::carry_out::step::approach_ranged::ApproachRanged;
use crate::game::carry_out::step::move_to_location::MoveToLocation;
use crate::game::carry_out::step::use_object::ApproachMelee;
use crate::game::carry_out::step::{CommandHost, StepCx};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::cast::use_ability::{Casting, UseAbility, UseStep};
use crate::game::commands::CommandData;
use crate::game::effects::projectiles;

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
        .chain(UseAbility::started(casting));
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
    let mode = match casting.stance {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    };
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
pub(super) fn run<N>(
    cx: &mut StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    step: &mut UseAbility,
    length_ms: &mut i32,
) -> Answer {
    let (object, now, ms) = (cx.object, cx.now, cx.update_ms);
    let mut answer = Answer::GoingOn;
    let mut launched = None;
    host.using(cx.game, now, ms, &mut |game, caster| {
        let casting = &mut step.casting;
        answer = match step.step {
            UseStep::Turn => casting.turn_run(game, caster, object),
            UseStep::Pending => casting.pending_run(game, caster, object),
            UseStep::Conjure => casting.conjure_run(game.world, game.tables, caster, object, length_ms),
            UseStep::Cast => {
                let (answer, projectile) = casting.cast_run(game, caster, object);
                launched = projectile;
                answer
            }
        };
    });
    if let Some(launched) = launched {
        let projectile = projectiles::launch_ability_projectile(cx.game.world, cx.game.tables, &launched);
        host.launched(projectile, &launched);
    }
    if let Some(o) = cx.game.world.orders_mut(object) {
        o.sub_actions.hand_on_use(step.casting);
        if step.step == UseStep::Pending && answer == Answer::Done {
            for queued in UseAbility::queued_by_pending(step.casting) {
                o.sub_actions.push(queued);
            }
        }
    }
    answer
}

/// A use's step a load put back ([`crate::game::carry_out::sub_actions::SubAction::Resume`], `CurrentActionQueue::Read`
/// 0x00747100 appending each as saved) at its first run: the use's state made from the command under way
/// (`Casting::begin`, as the use's start makes it, `Commands::UseAbilityStart` 0x00743F50) and the step made that use's
/// step of its saved type, the steps behind it given the same state. A conjure saved set up (its flag 0) goes on
/// counting down what was left of its length, its clip not played again (`CSSubActionHandler::Conjure` 0x007A66A0 past
/// its first run). False where the command makes no use: the step is then done.
pub(super) fn resume<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, entry: &mut Entry, kind: u32) -> bool {
    let Some(step) = UseStep::of(kind) else {
        return false;
    };
    let Some(command) = cx.game.world.under_way(cx.object).cloned() else {
        return false;
    };
    let (object, now, ms) = (cx.object, cx.now, cx.update_ms);
    let mut casting = None;
    host.using(cx.game, now, ms, &mut |game, caster| {
        casting = Casting::begin(game, caster, object, &command);
    });
    let Some(mut casting) = casting else {
        return false;
    };
    if step == UseStep::Conjure && entry.record.data.is_flag_set(0) {
        let from = now - entry.spent_ms as f32 / crate::ai::ai_slice::MS_PER_SECOND;
        casting.phase = crate::game::cast::use_ability::CastPhase::Conjure {
            from,
            until: from + entry.length_ms as f32 / crate::ai::ai_slice::MS_PER_SECOND,
            loop_from: None,
        };
    }
    entry.action = SubAction::Use(Box::new(UseAbility { step, casting }));
    if let Some(o) = cx.game.world.orders_mut(object) {
        o.sub_actions.hand_on_use(casting);
    }
    true
}

/// `Commands::UseAbilityEnd` (0x00746BA0) on the caster's body for a use that did not succeed: handed back, or only its
/// path let go where a command that plays its own clips has taken its place ([`Casting::end_on_body`]). A use that
/// succeeded handed its body back as its cast was done.
pub(super) fn use_end<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, after: Option<i32>) {
    let (now, ms) = (cx.now, cx.update_ms);
    host.using(cx.game, now, ms, &mut |_, caster| {
        Casting::end_on_body(caster, after);
    });
}
