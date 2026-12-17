use super::*;
use crate::game::carry_out::tests::Bare;
use crate::game::carry_out::{StepCx, step_commands};
use crate::game::swing::{AIM, FIRE};
use crate::scripting::commands::names::{SET_AIM_LOOP_DURATION, SET_ATTACK_DURATION};
use crate::scripting::value::Value::{Float, Object};
use crate::test_support::call;

/// Aim consumes the last millisecond of the update at 1500 (0x0073CBEC). AimWait starts at 1550,
/// so at 2000 it still has 50 ms left and must check the target (0x007A24AD).
#[test]
fn aim_wait_checks_the_target_until_the_attacker_spends_the_wait() {
    let mut world = World::default();
    let (attacker, target, mut order) = attacking(&mut world, 1);
    order.ranged = Some(20.0);
    at_blow(&mut world, attacker, order, StrikeKind::Shot, None);
    call(
        &mut world,
        attacker,
        SET_ATTACK_DURATION,
        &[Object(attacker), Float(1.5)],
    );
    call(
        &mut world,
        attacker,
        SET_AIM_LOOP_DURATION,
        &[Object(attacker), Float(0.5)],
    );
    let mut body = Bare {
        here: HERE,
        ..Default::default()
    };
    body.carrier.orientation = Some(Vec3::X);
    body.clips.extend([(AIM, 1.5), (FIRE, 0.433)]);
    body.carrier.clips.clone_from(&body.clips);
    for ms in (0..=2000).step_by(50) {
        if ms == 2000 {
            assert_eq!(current_kind(&world, attacker), Some(ATTACK));
            world.set_dead_for_test(target, true);
        }
        let mut f = functions(&mut world);
        f.game.tables = &BOWS;
        let mut cx = StepCx {
            game: &mut f.game,
            ctx: crate::ai::move_update::PathContext {
                scene: None,
                focus: None,
            },
            object: attacker,
            now: ms as f32 / 1000.0,
            frame_ms: 50.0,
            update_ms: 50.0,
        };
        step_commands(&mut cx, &mut body);
    }
    assert_eq!(
        world.command_ends(attacker).last().map(|end| end.status),
        Some(TARGET_DESTROYED)
    );
}
