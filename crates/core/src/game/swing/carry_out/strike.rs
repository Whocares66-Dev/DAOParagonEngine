//! Strike dispatch, melee blows, and the progress of a strike already under way.

use super::super::{ATTACK_SWING, AttackOrder, SWING_SECONDS, SwingState, aim_wait_failure};
use super::ranged::{advance_projectile, shoot};
use super::{AttackHost, fail};
use crate::game::carrier::Blend;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::commands::{SUBACTION_SHOT, SUBACTION_SWING, SUBACTION_TURN_ATTACK};
use crate::game::sync::Placement;
use crate::scripting::commands::Functions;

/// Which blow a strike step deals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrikeKind {
    /// Sub-action 1, `CSSubActionHandler::Swing` (0x007A87C0): a melee swing, byte 1.
    Swing,
    /// Sub-action 2, `CSSubActionHandler::ShotPending` (0x007A6490): a shot, byte 0. The exe's step queues the Aim's
    /// play (37), the aim's wait (6) and Fire's play (37) behind it (`QueueAimFireIfSeen` 0x007A4DD0); here they are
    /// this step's own phases, timed by its plan ([`super::super::plan_shot`]), as the arrow's load and launch are their
    /// clips'.
    Shot,
    /// Sub-action 13, `CSSubActionHandler::AttackPendingTurn` (0x007A3440): the side turn attack, byte 1.
    TurnAttack,
}

/// The blow's step (sub-action 1, 2 or 13): the order, the kind, and the blow once set up at its first run.
#[derive(Clone)]
pub struct Strike {
    pub kind: StrikeKind,
    pub order: AttackOrder,
    pub swing: Option<SwingState>,
}

impl std::fmt::Debug for Strike {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("Strike")
            .field("kind", &self.kind)
            .field("order", &self.order)
            .field("set_up", &self.swing.is_some())
            .finish()
    }
}

impl StrikeKind {
    /// The exe's type of the step.
    pub fn number(self) -> u32 {
        match self {
            Self::Swing => SUBACTION_SWING,
            Self::Shot => SUBACTION_SHOT,
            Self::TurnAttack => SUBACTION_TURN_ATTACK,
        }
    }

    /// The kind of a blow's type, none for another.
    pub fn of(kind: u32) -> Option<Self> {
        match kind {
            SUBACTION_SWING => Some(Self::Swing),
            SUBACTION_SHOT => Some(Self::Shot),
            SUBACTION_TURN_ATTACK => Some(Self::TurnAttack),
            _ => None,
        }
    }

    /// The step's byte, which keeps it from a soft clear (`AttackPrepare` 0x007A6150: `AddSubAction(1, .., 0, 1, 0)`
    /// and `AddSubAction(0xD, .., 0, 1, 0)`, `AddSubAction(2, .., 0, 0, 0)`).
    pub(crate) fn uninterruptible(self) -> bool {
        self != Self::Shot
    }
}

/// One run of the blow's step: its first sets it up (COMMAND_PENDING asked of the scripts, or the command's forced
/// result taken, then the swing's clip, the shot's plan or the side clip), its later ones carry it on until its time is
/// out. Its length, milliseconds, is written for a save (`SubAction` +0x14).
pub(crate) fn strike_run(
    f: &mut Functions<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    step: &mut Strike,
    length_ms: &mut i32,
) -> Answer {
    let now = host.now();
    let target = step.order.target;
    let Some(s) = step.swing.as_mut() else {
        let set_up = match step.kind {
            StrikeKind::TurnAttack => pending_turn(f, host, object, target),
            StrikeKind::Swing | StrikeKind::Shot => {
                // The pending step (COMMAND_PENDING asked of the scripts, or the command's forced result taken). Its
                // failures come in the exe's order, the attacker's before the target's (`Swing` 0x007A87C0: dead -1 at
                // 0x007A8820, its flags' bit 4 -8 at 0x007A8830, then the target gone or dead -7 at 0x007A888A;
                // `ShotPending` 0x007A6490: -3, -8, -7): no test of the target is made ahead of it here.
                let ranged = step.kind == StrikeKind::Shot;
                match crate::game::combat::attack::swing::attack_pending(&mut f.game, object, target, ranged) {
                    Err(status) => Err(status),
                    Ok(swing) if ranged => Ok(shoot(f, host, object, target, swing)),
                    Ok(swing) => melee_swing(f, host, object, target, swing),
                }
            }
        };
        return match set_up {
            Err(status) => fail(host, object, status),
            Ok(None) => Answer::Done,
            Ok(Some(swing)) => {
                *length_ms = ((swing.until - now) * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
                step.swing = Some(swing);
                Answer::GoingOn
            }
        };
    };
    // A shot's aim wait, each run until it is over (`CSSubActionHandler::AimWait` 0x007A2410): the cone is measured
    // from the shooter's orientation vector. An attack keeps no point to aim at beside its target.
    if s.aim_wait.is_some_and(|(from, to)| now >= from && now < to) {
        let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(&mut f.game, object, target);
        let failure = aim_wait_failure(
            f.game.world,
            object,
            target,
            None,
            host.orientation(),
            // The call at 0x007A24CD (`Combat::LineOfSight` 0x0067C750).
            || host.shot_sight(ray, target),
            // The call at 0x007A252D (`Combat::LineOfSightToPoint` 0x0067C700).
            |r| host.point_sight(r),
        );
        if let Some(status) = failure {
            return fail(host, object, status);
        }
    }
    // The swing's later runs (`CSSubActionHandler::Swing` 0x007A87C0) test the attacker first, as its first did: dead
    // (-1, 0x007A8820) or its effects' bit 4 (-8, 0x007A8830), before the wait (0x007A8867), so no blow left lands.
    if step.kind == StrikeKind::Swing
        && let Some(status) =
            crate::game::combat::attack::swing::swing_run_failure(f.game.world, f.game.tables(), object)
    {
        return fail(host, object, status);
    }
    swinging(f, host, object, target, s)
}

/// The swing or the shot under way: a shot's clips' steps and its arrow's load and launch, then done at the swing's
/// time. A melee swing's blows and its target's evade are not struck here: they are its clip's impact and reaction
/// events, handed out in the client pass (`animation/clip_events.rs`). A shot's blow is its arrow's, landed when it
/// arrives (`CProjectile::Arrive` 0x007E90B0), after the command if need be.
fn swinging(f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32, target: u32, s: &mut SwingState) -> Answer {
    let now = host.now();
    // A shot's clips' events are the animation's: they do not advance while the creature is out of the scene (the band
    // pass's show distance), so they wait for its return, while the command's own time goes on.
    s.wait_for_scene(crate::world::objects::scene::away(f.game.world, object));
    while let Some(&(at, row, repeat, blend)) = s.steps.first()
        && now >= at
    {
        s.steps.remove(0);
        host.play(row, repeat, blend);
    }

    advance_projectile(f, host, object, target, s, now);
    if now >= s.until {
        host.say(format!("{now:.2} s: object {object}'s blow at {target} is over"));
        return Answer::Done;
    }
    Answer::GoingOn
}

/// `CSSubActionHandler::AttackPendingTurn` (sub-action 13, 0x007A3440,
/// [`crate::game::combat::attack::turn_toward::attack_pending_turn`]): COMMAND_PENDING, then the side clip (179 right,
/// 180 left) played as sub-action 37 with its flag 2 and the yaw it turns to (float 2), the placement's share 0.25
/// (float 1, which `PlayAnimation` hands `ApplyAnimationPlacement`): the clip's root motion eases the facing there
/// (`ApplyAnimationPlacement` 0x007A3370). Its blows are the clip's AttackImpact events, as a swing's; no reach,
/// elevation or sight is tested, and the command's forced result is not passed to it. The step's time is the row's
/// `AnimationStepLength` (0x006957A0, `PlayAnimation` 0x007A4390 with flags 3 and 4 clear: the clip and what it runs on
/// into up to the first loop).
fn pending_turn(
    f: &mut Functions<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    target: u32,
) -> Result<Option<SwingState>, i32> {
    let now = host.now();
    let turn = crate::game::combat::attack::turn_toward::attack_pending_turn(&mut f.game, object, target)?;
    let swing = f.game.world.creature(object).map_or_else(Swing::default, |o| Swing {
        hands: o.attack.hands,
        left: false,
    });
    if host.clip(turn.clip).is_none() {
        // No clip for the row: `CSSubActionHandler::PlayAnimation` 0x007A4390 answers -3 (`return 0xfffffffd` at its
        // `HasAnimName` test), the command fails.
        return Err(crate::game::combat::attack::swing::PLAY_REFUSED);
    }
    let seconds = host.step_seconds(f.game.world, object, turn.clip);
    // Sub-action 37's play at its default rate (int 7 unset: 2.5, `PlayAnimation` 0x007A4390), the usual blend.
    host.play(turn.clip, false, Blend::Usual);
    host.placed(
        object,
        turn.clip,
        seconds,
        Placement {
            position: None,
            facing: Some(turn.facing),
            percentage: crate::game::combat::attack::turn_toward::PENDING_TURN_BLEND,
        },
    );
    let results = swing.hands.map(|h| h.result);
    host.say(format!(
        "{now:.2} s: object {object} turn-attacks {target}: {results:?}, row {}, to {:.0} degrees",
        turn.clip, turn.facing
    ));
    Ok(Some(SwingState {
        swing,
        is_swing: false,
        melee: true,
        until: now + seconds,
        steps: Vec::new(),
        aim_wait: None,
        shot: None,
        away: crate::world::objects::scene::away(f.game.world, object),
    }))
}

/// The swing (`CSSubActionHandler::Swing` 0x007A87C0) once COMMAND_PENDING has answered or the command forces a result:
/// the clip picked by the merged result and the hands' mask ([`crate::game::combat::attack::swing::swing_key`]; a
/// result of 0 plays nothing and the swing is over at once, with no blow), played as `PlayAttackAnimationRow`
/// (0x006A41A0) times it; then the lunge to the attacker's ring place
/// ([`crate::game::combat::attack::swing::swing_lunge`]), whose ring with no room fails the swing -5 with its clip
/// begun.
pub(super) fn melee_swing(
    f: &mut Functions<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    target: u32,
    swing: Swing,
) -> Result<Option<SwingState>, i32> {
    let now = host.now();
    // GetSwingResults reads the creature's weapon style as it is now (GetWeaponStyle 0x006A3C30), not the one its
    // figure was built with: a creature that switched weapon sets swings as the set it holds. A bare model, with
    // nothing equipped in the world, is taken in the style it was built in.
    let armed = f.game.world.holdings(object).is_some_and(|h| !h.equipped.is_empty());
    let style = f
        .game
        .world
        .get(object)
        .map_or(crate::game::combat::combat_data::WeaponStyle::None, |_| {
            if armed {
                f.game
                    .world
                    .creature(object)
                    .map_or(crate::game::combat::combat_data::WeaponStyle::None, |c| {
                        c.combat.weapon_style()
                    })
            } else if host.built_dual_wield() {
                crate::game::combat::combat_data::WeaponStyle::DualWield
            } else {
                crate::game::combat::combat_data::WeaponStyle::None
            }
        });
    let forced = crate::game::combat::attack::swing::forced_result(f.game.world, object);
    let (result, mask) = crate::game::combat::attack::swing::swing_key(&swing, forced, style);
    if result == 0 {
        // No animation, +0x14 = 0 and flag 0 left clear: `RemainingMs` < 1 answers 1 at once (0x007A8A7F ->
        // 0x007A8BB0).
        host.say(format!(
            "{now:.2} s: object {object}'s swing at {target} merges to no result: no clip"
        ));
        return Ok(None);
    }
    // The row of table 104 for the merged result and the hands that struck, never the attacker's last for that key
    // (`PickNonRepeating` 0x00A3AFE0, the call at 0x007A8A2D).
    let tables = f.game.tables();
    // The picker is held across the pick, which draws from the world's randoms.
    let mut swing_rows = std::mem::take(f.game.world.swing_rows_mut());
    let row = swing_rows.pick(tables, object, result, mask, f.game.world.random_mut());
    *f.game.world.swing_rows_mut() = swing_rows;
    // `HasAnimation(row)` else Attack v1 (0x006A41A0).
    let row = if host.clip(row).is_some() { row } else { ATTACK_SWING };
    let clip = host.clip(row);
    // Its time, speed and fade in, as the swing's play call works them out (0x006A41A0,
    // [`crate::game::combat::attack::swing::swing_timing`]).
    let duration = f
        .game
        .world
        .creature(object)
        .map_or(0, |o| o.combat.attack_duration_ms());
    let timing = crate::game::combat::attack::swing::swing_timing(duration, clip, SWING_SECONDS);
    let (seconds, speed) = (timing.seconds, timing.speed);
    match clip {
        Some(_) => host.play_at(row, speed, timing.fade),
        None => host.play_pause(),
    }
    // The play begins the attacker's root motion anew (`RootMotion::Start` 0x00A65BD0, from `PlayAnimationById`
    // 0x00A5E670): no gob track held (a swing's clip moves the body by the lunge alone), its place and facing, the
    // swing's rate; the lunge's target and flags are set beside it after.
    if let Some(&crate::world::state::object::place::Place {
        position: place,
        orientation,
        ..
    }) = f.game.world.place(object)
        && let Some(c) = f.game.world.creature_mut(object)
    {
        c.root_motion.play(None, place, orientation, speed);
    }
    // The lunge, after the play (0x007A8A8E), only for a swing of some time (0x007A8A88 `JLE` past it): to the
    // attacker's ring place, fitted with the attacker's own personal space (the 0.0 the swing pushes is never read,
    // 0x006A8F47).
    if seconds > 0.0 {
        let tables = f.game.tables();
        let lunge = crate::game::combat::melee_ring::with_own_stamp_lifted(f.game.world, object, |world| {
            crate::game::combat::attack::swing::swing_lunge(
                world,
                tables,
                object,
                target,
                crate::game::combat::melee_ring::RingFit::WalkGrid,
            )
        })?;
        if let Some(to) = lunge {
            host.say(format!("{now:.2} s: object {object} lunges to {to:.2?}"));
        }
    }
    // The blow lands when the clip's AttackImpact event is handed out (`animation/clip_events.rs`): a creature that
    // plays no clip for the row strikes nothing.
    let results = swing.hands.map(|h| h.result);
    host.say(format!(
        "{now:.2} s: object {object} swings at {target}: {results:?} as {result} (forced {forced}) for {seconds:.2} s, row {row}"
    ));
    Ok(Some(SwingState {
        swing,
        is_swing: true,
        melee: true,
        until: now + seconds,
        steps: Vec::new(),
        aim_wait: None,
        shot: None,
        away: crate::world::objects::scene::away(f.game.world, object),
    }))
}
