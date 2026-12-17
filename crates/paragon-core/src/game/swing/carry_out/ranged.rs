//! Shot planning and the arrow's load and launch events.

use super::super::{AIM, AIM_LOOP, FIRE, Shot, ShotClips, ShotEvents, ShotPlan, SwingState, WITHDRAW, plan_shot};
use super::AttackHost;
use crate::game::Game;
use crate::game::cast::PROJECTILE_HEIGHT;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::effects::projectiles::{CONSTRUCTED_POINT, launch_projectile, load_projectile};
use crate::math::Vec3;

/// Runs the projectile events when their shot clips reach them.
pub(super) fn advance_projectile(
    f: &mut Game<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    target: u32,
    s: &mut SwingState,
    now: f32,
) {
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
    if now >= shot.launch_at {
        let (row, seconds) = (shot.row, shot.seconds);
        s.shot = None;
        if let Some(id) = crate::game::combat::ability::projectile_launched(f, object, None) {
            launch_projectile(f, id);
        }
        let at = |id: u32| f.world.place(id).map(|o| o.position + Vec3::Z * PROJECTILE_HEIGHT);
        if let (Some(from), Some(to)) = (at(object), at(target)) {
            host.arrow_launched(object, target, row, from, to, seconds);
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
    // A cast or shot clip's events as the host has them: the projectile's load (9) second, its launch (10) third.
    let (load, launch) = (1, 2);
    // The scripts' times as the combat record holds them after COMMAND_PENDING (+0x64, +0x60).
    let (attack_duration_ms, aim_loop_ms) = f
        .world
        .creature(object)
        .map_or((0, 0), |o| (o.combat.attack_duration_ms(), o.combat.aim_loop_ms()));
    let ShotPlan {
        aim_seconds,
        aim_speed,
        wait,
        fire_at,
        fire_seconds,
        launched,
        load_at,
        steps,
    } = plan_shot(
        now,
        attack_duration_ms,
        aim_loop_ms,
        &ShotClips {
            aim: host.clip(AIM),
            aim_loop: host.clip(AIM_LOOP).is_some(),
            fire: host.clip(FIRE),
            withdraw: host.clip(WITHDRAW),
        },
        &ShotEvents {
            aim_load: host.cast_events(AIM)[load],
            fire_load: host.cast_events(FIRE)[load],
            fire_launch: host.cast_events(FIRE)[launch],
        },
    );
    // How long the arrow is heard to fly (prj_base's flight of the weapon's projectile), for its launch's sound.
    let flight = crate::game::combat::attack::reach::ranged_flight_seconds(f, object, target);
    let row = crate::game::combat::attack::reach::ranged_projectile(f, object);
    // The aim's PlayAnimation (`QueueAimFireIfSeen` 0x007A4DD0: row 0xF9 at its length over the attack's duration,
    // float 3), its play `Play(0xF9, speed, 2.5, 1)` (0x007A4390, the default blend).
    let blend = crate::game::commands::animation::Blend::DEFAULT.code();
    crate::animation::play::played(f.world, f.tables, object, AIM, aim_speed, blend, true);
    let results = swing.hands.map(|h| h.result);
    host.say(format!(
        "{now:.2} s: object {object} shoots at {target}: {results:?}, aim {aim_seconds:.2} s, wait {wait:.2} s, fire {fire_seconds:.2} s"
    ));
    Some(SwingState {
        swing,
        is_swing: false,
        melee: false,
        until: fire_at + fire_seconds,
        steps,
        away: crate::world::objects::scene::away(f.world, object),
        aim_wait: Some((now + aim_seconds, fire_at)),
        shot: row.map(|row| Shot {
            row,
            load_at,
            launch_at: fire_at + launched,
            seconds: flight,
            projectile: None,
        }),
    })
}
