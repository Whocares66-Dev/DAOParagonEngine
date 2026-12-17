//! An attack as steps of its command (`Commands::AttackStart` 0x00742FD0 and the handlers of its sub-actions 4 or 15,
//! 50, 39 and 1, 2 or 13), and its end on the attacker's body (`Commands::AttackEnd` 0x00746B30).
//!
//! For the game: a creature told to attack walks into reach, draws, turns and strikes once; the rule of each step is
//! the attack's ([`crate::game::swing::carry_out`]), but the approach's, which is the walks' own (sub-action 4 or 15). In
//! order: the command's start puts the approach and the preparation on the list ([`attack_start`]); each run of one of
//! its other steps asks the attacker's body through the host's
//! attack questions ([`run`]); at the command's end, however it ended, the body stands, a ranged weapon's attacker
//! whose attack did not succeed with its pause ([`attack_end`]).

use crate::game::carry_out::step::approach_ranged::ApproachRanged;
use crate::game::carry_out::step::use_object::ApproachMelee;
use crate::game::carry_out::step::{CommandHost, StepCx, stand};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::swing::carry_out::{prepare_run, strike_run, turn_run};

/// The weapon-state mode `Commands::AttackStart` (0x00742FD0) gives its approach (`SetInteger(2, 1)` on sub-action 4's
/// and 15's data): the weapons drawn over the legs on the walk's first run (`SetWeaponState` 0x007A4F90, any mode but 0
/// and 2).
const ATTACK_APPROACH_DRAWS: i32 = 1;

/// `Commands::AttackStart` (0x00742FD0) for the creature's command: the approach and the preparation (50) put on its
/// list, each with byte 0 (`PUSH 0` at 0x00743134, 0x007431D4, 0x0074322B); none for a target id naming no object, so
/// the command, with no step, ends with success at its next step. The approach is the walks' own: for a ranged weapon
/// sub-action 15 ([`ApproachRanged`]) with float 0 the weapon's range, float 1 both personal spaces and flag 7 its
/// sight (0x00743110); else 4 ([`ApproachMelee`]), the walker's place on a creature's melee ring or another object's
/// spot. Int 2 draws (1), float 5 the command's timeout.
pub(super) fn attack_start(cx: &mut StepCx<'_, '_>, target: u32, timeout: Option<f32>) {
    let object = cx.object;
    let Some(order) = crate::game::swing::attack_start(cx.game.world, cx.game.tables, object, target) else {
        return;
    };
    let approach = match order.ranged {
        Some(range) => {
            let mut walk = ApproachRanged {
                mode: ATTACK_APPROACH_DRAWS,
                timeout,
                sight: true,
                ..ApproachRanged::new(target, (range, order.spaces), false)
            };
            walk.walk.no_run = true;
            SubAction::ApproachRanged(walk)
        }
        None => SubAction::ApproachMelee(ApproachMelee::new(target, timeout, ATTACK_APPROACH_DRAWS)),
    };
    if let Some(o) = cx.game.world.orders_mut(object) {
        o.sub_actions.push(Entry::giving_way(approach));
        o.sub_actions.push(Entry::giving_way(SubAction::AttackPrepare(order)));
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
            SubAction::AttackPrepare(order) => prepare_run(game, attacker, object, *order),
            SubAction::AttackTurn { order, turning } => turn_run(game, attacker, object, order.target, turning),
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
    let ranged = crate::game::items::equipment::has_ranged_weapon(cx.game.world, cx.game.tables, cx.object);
    if crate::game::combat::attack::swing::attack_end(status, ranged) {
        // `Play(1, 1.0, -2.0, 1)` (0x00746B30).
        let fifth = crate::game::performing::BLEND_CODE_FIFTH;
        crate::animation::play::played(cx.game.world, cx.game.tables, cx.object, 1, 1.0, fifth, true);
    }
    stand(host);
}
