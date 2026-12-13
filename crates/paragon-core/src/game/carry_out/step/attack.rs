//! An attack as steps of its command (`Commands::AttackStart` 0x00742FD0 and the handlers of its sub-actions 4 or 15,
//! 50, 39 and 1, 2 or 13), and its end on the attacker's body (`Commands::AttackEnd` 0x00746B30).
//!
//! For the game: a creature told to attack walks into reach, draws, turns and strikes once; the rule of each step is
//! the attack's ([`crate::game::swing::carry_out`]). In order: the command's start puts the approach and the
//! preparation on the list ([`attack_start`]); each run of one of its steps asks the attacker's body through the host's
//! attack questions ([`run`]); at the command's end, however it ended, the body stands, a ranged weapon's attacker
//! whose attack did not succeed with its pause ([`attack_end`]).

use crate::game::approach;
use crate::game::carry_out::step::{CommandHost, StepCx, stand, use_object};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::combat::attack::reach;
use crate::game::commands::CommandData;
use crate::game::swing::carry_out::{approach_run, attack_steps, prepare_run, strike_run, turn_run};

/// The weapon-state mode `Commands::AttackStart` (0x00742FD0) gives its melee approach (`SetInteger(2, 1)` on
/// sub-action 4's data): the weapons drawn over the legs on the walk's first run (`SetWeaponState` 0x007A4F90, any mode
/// but 0 and 2).
const ATTACK_APPROACH_DRAWS: i32 = 1;

/// `Commands::AttackStart` (0x00742FD0) for the creature's command: the approach and the preparation put on its list
/// ([`attack_steps`]); none for a target id naming no object, so the command, with no step, ends with success at its
/// next step. The approach's timeout is the command's float 5. A melee approach at a target that is no creature is the
/// walk to its spot ([`use_object::melee_approach_at_object`]), not a ring place.
pub(super) fn attack_start(cx: &mut StepCx<'_, '_>, command: &CommandData) {
    let object = cx.object;
    let target = command
        .objects
        .first()
        .copied()
        .unwrap_or(crate::scripting::value::OBJECT_INVALID);
    let Some(order) = crate::game::swing::attack_start(cx.game.world, cx.game.tables, object, target) else {
        return;
    };
    let timeout = approach::approach_timeout(command);
    let steps = attack_steps(order, timeout, cx.now);
    if let Some(o) = cx.game.world.orders_mut(object) {
        for step in steps {
            o.sub_actions.push(step);
        }
    }
}

/// Both melee walks save as sub-action 4. Choose the handler on first execution, when the
/// target is available even for a restored queue. Keep the entry's saved timing and flags.
pub(super) fn resolve_melee(world: &crate::world::World, action: &mut SubAction) {
    if let SubAction::AttackApproach(step) = action
        && !step.approach.begun
        && step.order.ranged.is_none()
        && let Some(walk) =
            use_object::melee_approach_at_object(world, step.order.target, step.approach.timeout, ATTACK_APPROACH_DRAWS)
    {
        *action = walk.action;
    }
}

/// One run of an attack's step by its kind, its questions of the body asked of the host's attack side
/// ([`CommandHost::attacking`]).
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, entry: &mut Entry) -> Answer {
    let (object, now, ms) = (cx.object, cx.now, cx.update_ms);
    let mut answer = Answer::GoingOn;
    let Entry { action, length_ms, .. } = entry;
    host.attacking(cx.game, now, ms, &mut |game, attacker| {
        answer = match action {
            SubAction::AttackApproach(step) => approach_run(game, attacker, object, step),
            SubAction::AttackPrepare(order) => prepare_run(game, attacker, object, *order),
            SubAction::AttackTurn { order, turning } => turn_run(game, attacker, object, *order, turning),
            SubAction::Strike(strike) => strike_run(game, attacker, object, strike, length_ms),
            _ => Answer::GoingOn,
        };
    });
    answer
}

/// `Commands::AttackEnd` (0x00746B30) on the attacker's body, at every end of the command, a clear's too
/// (`CSCommandHandler::End` 0x00742190 stores the clear's -2 at the handler's +0x50 before the end handler runs): where
/// the status is not 1 and the creature has a ranged weapon now (`HasRangedWeapon` 0x006A2AD0, asked at 0x00746B50) its
/// pause (row 1 at the blend code -2.0, [`CommandHost::pause_at_end`]), else the shared end's stand. A command that has
/// taken its place and plays its own clips at once (a use of an ability, an effect's pose) has only the path let go.
pub(super) fn attack_end<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, status: i32, after: Option<i32>) {
    use crate::game::commands::{EXECUTE_EFFECT, USE_ABILITY};
    if after.is_some_and(|k| k == USE_ABILITY || k == EXECUTE_EFFECT) {
        let walker = host.controller_mut();
        walker.path.clear();
        walker.next = 0;
        return;
    }
    let ranged = reach::has_ranged_weapon(cx.game, cx.object);
    if crate::game::combat::attack::swing::attack_end(status, ranged) {
        host.pause_at_end(cx.game.world);
    } else {
        stand(cx.game.world, host);
    }
}
