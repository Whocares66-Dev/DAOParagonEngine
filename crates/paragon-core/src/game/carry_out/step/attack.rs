//! An attack as steps of its command (`Commands::AttackStart` 0x00742FD0 and the handlers of its sub-actions 4 or 15,
//! 50, 39 and 1, 2 or 13). Its end (`Commands::AttackEnd` 0x00746B30) is the command's end's
//! (`crate::world::World::complete`).
//!
//! For the game: a creature told to attack walks into reach, draws, turns and strikes once; the rule of each step is
//! the attack's ([`crate::game::swing::carry_out`]), but the approach's, which is the walks' own (sub-action 4 or 15). In
//! order: the command's start puts the approach and the preparation on the list ([`crate::game::swing::attack_start`]); each run of one of
//! its other steps asks the attacker's body through the host's
//! attack questions ([`run`]).

use crate::game::carry_out::step::{CommandHost, StepCx};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::swing::carry_out::{prepare_run, strike_run, turn_run};

/// One run of an attack's step by its kind, its questions of the body asked of the host's attack side
/// ([`CommandHost::attacking`]).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, entry: &mut Entry) -> Answer {
    let (object, now, ms) = (cx.object, cx.now, cx.update_ms);
    let mut answer = Answer::GoingOn;
    let Entry {
        action,
        length_ms,
        spent_ms,
        record,
        ..
    } = entry;
    host.attacking(cx.game, now, ms, &mut |game, attacker| {
        answer = match action {
            // AimWait (0x007A2410) samples the duration only once. A saved wait
            // already in progress keeps its own clock even if combat data changed.
            SubAction::AimWait => {
                let data = &mut record.data;
                if !data.is_flag_set(0) {
                    data.set_flag(0, 1);
                    *length_ms = game.world.creature(object).map_or(0, |o| o.combat.aim_loop_ms());
                }
                if *length_ms <= *spent_ms {
                    Answer::Done
                } else {
                    let target = data.get(crate::game::data_arrays::Object::at(0));
                    crate::game::swing::check_aim(game, attacker, object, target, data.vectors().first().copied())
                        .map_or(Answer::GoingOn, Answer::Failed)
                }
            }
            SubAction::AttackPrepare(order) => prepare_run(game, attacker, object, *order),
            SubAction::AttackTurn { order, turning } => turn_run(game, attacker, object, order.target, turning),
            SubAction::Strike(strike) => strike_run(game, attacker, object, strike, *spent_ms, length_ms),
            _ => Answer::GoingOn,
        };
    });
    answer
}
