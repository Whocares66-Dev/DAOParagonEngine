//! Shot planning and the arrow's load and launch events.

use super::super::{Shot, SwingState, begin_aim};
use super::AttackHost;
use crate::game::Game;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::effects::projectiles::{CONSTRUCTED_POINT, launch_projectile, load_projectile};

/// Runs the projectile events when their shot clips reach them.
pub(super) fn advance_projectile(f: &mut Game<'_>, object: u32, target: u32, s: &mut SwingState, now: f32) {
    let Some(shot) = s.shot.as_mut() else {
        return;
    };
    // "Projectile Load" (`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60): the arrow made and held at the hand,
    // the main hand's record moved into it; the one place an arrow is made.
    if shot.projectile.is_none() && shot.load_at.is_some_and(|t| now >= t) {
        shot.projectile = load_projectile(f.world, f.tables, object, target, CONSTRUCTED_POINT, shot.row, None);
    }
    // "Projectile Fire" (`CCCreature::RaiseProjectileLaunched` 0x006AFA40, `CCObject::RaiseProjectileLaunched`
    // 0x006985A0): the oldest loaded projectile loosed and popped, nothing where none was loaded (a shot whose clips
    // have no load event makes no arrow and lands no blow).
    if shot.launch_at.is_some_and(|t| now >= t) {
        s.shot = None;
        if let Some(id) = crate::game::combat::ability::projectile_launched(f, object, None) {
            launch_projectile(f, id);
        }
    }
}

/// A ranged attacker's shot once in range and the scripts have answered (the attack's sub-action 2, `ShotPending`
/// 0x007A6490, then the steps `0x007A4DD0` queues, DAOLib src/dao/Animation.cpp), only where `Combat::LineOfSight`
/// (0x0067C750, no start point given) sees the target: unseen, nothing is queued and the step is done, the command with
/// no sub-actions left ending with success at the next step (StepCommands 0x0073D320), no shot made. Seen: `Aim` (249)
/// for the scripts' attack time where they set one (SetAttackDuration, for a humanoid), else at its own length; the aim
/// wait, SetAimLoopDuration's seconds; then `Fire` (243) at its own length and its Withdraw, with which the step ends.
/// The arrow is made at the load event and leaves at Fire's ProjectileFire event as its own object
/// ([`crate::game::effects::projectiles`]), its blow landing when it arrives, after the command if need be. A weapon
/// whose ammunition gives no projectile row makes no arrow, so its shot lands no blow (`OnAnimEventProjectileLoad`
/// 0x006B6F60 returns at 0x006B709F with no row).
pub(super) fn shoot(
    f: &mut Game<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    target: u32,
    swing: Swing,
) -> Option<SwingState> {
    let now = host.now();
    let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, target);
    if !host.shot_sight(ray, target) {
        host.say(format!("{now:.2} s: object {object} does not see {target}: no shot"));
        return None;
    }
    let plan = begin_aim(f, host, object);
    let row = crate::game::combat::attack::reach::ranged_projectile(f, object);
    let results = swing.hands.map(|h| h.result);
    host.say(format!(
        "{now:.2} s: object {object} shoots at {target}: {results:?}, aim {:.2} s, wait {:.2} s, fire {:.2} s",
        plan.aim_seconds,
        plan.wait.1 - plan.wait.0,
        plan.until - plan.wait.1
    ));
    Some(SwingState {
        swing,
        is_swing: false,
        melee: false,
        until: plan.until,
        steps: plan.steps(),
        away: crate::world::objects::scene::away(f.world, object),
        aim_wait: Some(plan.wait),
        shot: row.map(|row| Shot {
            row,
            load_at: plan.load_at,
            launch_at: plan.launch_at,
            projectile: None,
        }),
    })
}
