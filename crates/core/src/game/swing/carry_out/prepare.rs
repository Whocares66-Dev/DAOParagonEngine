//! Weapon preparation and the ordered sub-actions for each kind of attack.

use super::super::AttackOrder;
use super::{AttackHost, Strike, StrikeKind, fail};
use crate::game::carry_out::sub_actions::{Answer, DrawOn, Entry, SubAction};
use crate::scripting::commands::Functions;

/// `CSSubActionHandler::AttackPrepare` (sub-action 50, 0x007A6150), its one run: -7 for a target gone or with no health
/// left (`ForScript_IsDead` 0x00695300 at 0x007A61D5, a placeable as a creature); then `SetWeaponState(attacker, 1,
/// overlay 0)` (0x007A4F90): weapons not drawn get the standing draw put in front (sub-action 48 on fresh data asking a
/// draw, byte 1: `AddSubAction(0x30, .., 1, 1, 0)`), drawn ones have only the combat trees follow; then, for a ranged
/// weapon's attack (its int 1, the start's choice), the turn and the shot (39 and 2); for a melee attacker with
/// `HasTurnAttacks` and its target 45 to 135 degrees off its facing now, the side turn attack alone (13, 0x007A62C4);
/// else the turn and the swing (39 and 1). Done.
pub(crate) fn prepare_run(f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32, order: AttackOrder) -> Answer {
    let target = order.target;
    if f.game.world.get(target).is_none() || f.game.world.is_dead(target) {
        return fail(host, object, crate::game::combat::attack::TARGET_DESTROYED);
    }
    let drawn = f.game.world.creature(object).is_some_and(|o| o.combat.weapons_drawn());
    let draw = if drawn {
        // As asked: only the combat trees follow, under the guards at 0x007A509F and 0x007A50CC.
        host.full_stance(f.game.world, object, true);
        None
    } else {
        let now = host.now();
        host.say(format!("{now:.2} s: object {object} draws before its swing"));
        Some(Entry::new(
            SubAction::DrawOrSheathe {
                begun: false,
                on: DrawOn::Draw,
            },
            true,
        ))
    };
    let kind = if order.ranged.is_some() {
        StrikeKind::Shot
    } else if crate::game::combat::attack::swing::turn_attack_wanted(f.game.world, f.game.tables(), object, target) {
        StrikeKind::TurnAttack
    } else {
        StrikeKind::Swing
    };
    if let Some(o) = f.game.world.orders_mut(object) {
        let turn = (kind != StrikeKind::TurnAttack)
            .then(|| Entry::giving_way(SubAction::AttackTurn { order, turning: false }));
        for step in draw.into_iter().chain(turn) {
            o.sub_actions.push(step);
        }
        o.sub_actions.push(Entry::new(
            SubAction::Strike(Box::new(Strike {
                kind,
                order,
                swing: None,
            })),
            kind.uninterruptible(),
        ));
    }
    Answer::Done
}
