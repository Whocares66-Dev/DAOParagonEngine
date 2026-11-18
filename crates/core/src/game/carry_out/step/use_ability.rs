//! A use of an ability as steps of its command (`Commands::UseAbilityStart` 0x00743F50, `UseAbilityPending` 0x007A83F0,
//! `Conjure` 0x007A66A0, `UseAbility` 0x007A7440), and its end on the caster's body (`Commands::UseAbilityEnd`
//! 0x00746BA0).
//!
//! For the game: a creature told to use an ability walks into range, turns, asks the scripts, conjures and casts; the rule
//! of each step is the use's ([`crate::game::cast::use_ability::Casting`]). In order: the command's start checks the use
//! and puts its approach, turn and pending step on the list ([`use_start`]); each run of a step asks the caster's body
//! through the host's use questions, hands the use's state on to the steps behind it, and after an allowed pending step
//! puts the conjure and the use behind it ([`run`]); a projectile launched goes to the host to fly; at the end of a use
//! that did not succeed, the body is handed back ([`use_end`]).

use crate::game::carry_out::step::{CommandHost, StepCx};
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::use_ability::{Casting, UseAbility, UseStep};
use crate::game::commands::CommandData;
use crate::game::effects::projectiles;
use crate::scripting::delivery;

/// `Commands::UseAbilityStart` (0x00743F50) for the creature's command: the use's checks, then its steps on the list
/// ([`UseAbility::started`]); a use refused adds none and ends with success at the next step ([`Casting::begin`]).
pub(super) fn use_start<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now, ms) = (cx.object, cx.now, cx.update_ms);
    let mut casting = None;
    let game = &mut *cx.game;
    host.using(now, ms, &mut |caster| {
        casting = delivery::through_functions(game, |f| Casting::begin(f, caster, object, command));
    });
    let Some(casting) = casting else { return };
    if let Some(o) = cx.game.world.get_mut(object) {
        for step in UseAbility::started(casting) {
            o.sub_actions.push(step);
        }
    }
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
    let game = &mut *cx.game;
    host.using(now, ms, &mut |caster| {
        let casting = &mut step.casting;
        answer = delivery::through_functions(game, |f| match step.step {
            UseStep::Approach => casting.approach_run(f, caster, object),
            UseStep::Turn => casting.turn_run(f, caster, object),
            UseStep::Pending => casting.pending_run(f, caster, object),
            UseStep::Conjure => casting.conjure_run(f, caster, object, length_ms),
            UseStep::Cast => {
                let (answer, projectile) = casting.cast_run(f, caster, object);
                launched = projectile;
                answer
            }
        });
    });
    if let Some(launched) = launched {
        let projectile = projectiles::launch_ability_projectile(cx.game.world, cx.game.tables, &launched);
        host.launched(projectile, &launched);
    }
    if let Some(o) = cx.game.world.get_mut(object) {
        o.sub_actions.hand_on_use(step.casting);
        if step.step == UseStep::Pending && answer == Answer::Done {
            for queued in UseAbility::queued_by_pending(step.casting) {
                o.sub_actions.push(queued);
            }
        }
    }
    answer
}

/// A use a load put back with no conjure set up ([`crate::game::carry_out::sub_actions::SubAction::BeginAgain`]): its
/// start run again, its steps put behind this one, which is done.
pub(super) fn begin_again<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Answer {
    let Some(command) = cx.game.world.under_way(cx.object).cloned() else {
        return Answer::Done;
    };
    use_start(cx, host, &command);
    Answer::Done
}

/// `Commands::UseAbilityEnd` (0x00746BA0) on the caster's body for a use that did not succeed: handed back, or only its
/// path let go where a command that plays its own clips has taken its place ([`Casting::end_on_body`]). A use that
/// succeeded handed its body back as its cast was done.
pub(super) fn use_end<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, after: Option<i32>) {
    let (now, ms) = (cx.now, cx.update_ms);
    host.using(now, ms, &mut |caster| {
        Casting::end_on_body(caster, after);
    });
}
