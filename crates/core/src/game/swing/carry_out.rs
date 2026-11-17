//! An attack command's steps carried out (DAOLib dev/COMBAT.md, "The attack command"; dev/TURN_BASED.md, "How close a
//! melee attack strikes from"). One command is one swing: the attacker walks into reach of its target, turns to face it,
//! the scripts resolve the blow in COMMAND_PENDING ([`crate::game::combat::attack::swing::attack_pending`]), the swing
//! plays, its impact sends the attacker ATTACK_IMPACT per hand ([`crate::game::combat::attack::swing::attack_impact`]),
//! and the command ends with COMMAND_SUCCESSFUL, after which the AI queues the next. A ranged weapon's attacker (Type 5 or
//! 6, a bow or a staff) approaches into its band and shoots; a melee one walks to its place on the target's melee ring
//! (the places' layout: DAOLib dev/TURN_BASED.md:201-247). A large creature with turn attacks strikes to the side. A
//! shot's arrow flies as its own object once loosed ([`super::fly_arrows`]).
//!
//! The command is its steps on its owner's list ([`crate::game::carry_out::sub_actions`]), in order:
//! 1. the approach (sub-action 4, `CSSubActionHandler::ApproachMelee` 0x007AA560, to the attacker's place on the
//!    target's melee ring; or 15, `ApproachRanged` 0x007AA200, into the weapon's band): [`approach_run`];
//! 2. the preparation (50, `CSSubActionHandler::AttackPrepare` 0x007A6150): the weapons drawn standing where they are
//!    not (48 put in front), then the turn and the swing or the shot, or the side turn attack alone: [`prepare_run`];
//! 3. the turn to face the target (39, `TurnToObject` 0x007A69E0 through `TurnToward` 0x007A51F0): [`turn_run`];
//! 4. the blow: the swing (1, `CSSubActionHandler::Swing` 0x007A87C0), the shot (2, `ShotPending` 0x007A6490 and the
//!    aim and fire it queues) or the side turn attack (13, `AttackPendingTurn` 0x007A3440): [`strike_run`].
//!
//! `Commands::AttackStart` (0x00742FD0) adds the first two with byte 0 ([`AttackOrder`]); `AttackPrepare` adds the swing
//! and the side turn attack with byte 1 and the turn and the shot with byte 0, so a soft clear ends the attack but for
//! its swing and its draw. A step's failure is its answer, with which the runner ends the command; the attack's end on
//! the body (`Commands::AttackEnd` 0x00746B30) is the command's end's, at the owner's next step
//! ([`crate::game::carry_out::step`]).
//!
//! What a step asks of the attacker's body (its clips, its walk, its turn, its root motion) and of the scene (the level's
//! rays, the walk grid, the arrows shown and heard) it asks of its [`AttackHost`], which the app answers with Bevy's
//! players and the install. What a use's steps ask too is [`CarrierHost`]'s.

use super::{
    AIM, AIM_LOOP, ARROW_LAUNCH_HEIGHT, ATTACK_SWING, ArrowAway, AttackOrder, FIRE, Impact, NO_SPACE, SWING_SECONDS,
    Shot, ShotClips, ShotEvents, ShotPlan, SwingState, WITHDRAW, aim_wait_failure, arrow_aim_of, plan_shot, strike,
};
use crate::game::approach::{Approach, Ranged};
use crate::game::carrier::{Blend, CarrierHost, turn_to_face};
use crate::game::carry_out::sub_actions::{Answer, DrawOn, Entry, SubAction};
use crate::game::cast::PROJECTILE_HEIGHT;
use crate::game::combat::attack::combat_data::Swing;
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::game::sync::Placement;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;

/// The weapon style of a creature with a weapon in each hand, the one `CCCreature::GetSwingResults` (0x006A40D0, the
/// compare at 0x006A4130) takes each hand's own bit of the swing's mask for ([`crate::game::combat::attack::swing::swing_key`]).
const STYLE_DUAL_WEAPONS: i32 = 2;

/// What an attack asks of its host beside what every carrier asks ([`CarrierHost`]): the attacker's body as the
/// sub-action handler drives it, its swings' clips, and the scene its arrows are shown and heard in.
pub trait AttackHost: CarrierHost {
    /// The approach's arrival (`StopMovement`): the movement controller leaves its moving state, so the turn can begin
    /// from idle. No clip is asked for; the controller's own stop plays.
    fn stop_movement(&mut self);
    /// The row's clip played once at `speed`, faded in over `fade` seconds (none: the usual blend); the creature has it.
    fn play_at(&mut self, row: i32, speed: f32, fade: Option<f32>);
    /// The pause played, looping, at the usual blend: what a creature with no clip for a step's row shows.
    fn play_pause(&mut self);
    /// Whether the creature's figure was built with a weapon in each hand: the style of a bare model, with nothing
    /// equipped in the world.
    fn built_dual_wield(&self) -> bool;
    /// `AnimationStepLength` (0x006957A0) of the row over the creature's own trees, seconds: the clip and what it runs on
    /// into, up to the first loop ([`crate::animation::animation_step_length`]).
    fn step_seconds(&self, world: &World, object: u32, row: i32) -> f32;
    /// A swing's lunge: the root motion to `to` at the swing clip's `rate`.
    fn lunge(&mut self, object: u32, to: Vec3, rate: f32);
    /// The row's clip, of `seconds`, given an animation placement (`ApplyAnimationPlacement` 0x007A3370).
    fn placed(&mut self, object: u32, row: i32, seconds: f32, placement: Placement);
    /// The shot's arrow, made, shows held at the shooter's hand this frame: a child of its Prop01 at `at` in that node's
    /// frame, its crust effect `crust` (0 for none) placed on it (`CProjectile::AttachToHoldNode` 0x007E6F70).
    fn arrow_held(&mut self, shooter: u32, key: u32, row: i32, at: Vec3, crust: i32);
    /// The arrow let go, for its sound: from where to where it is heard to fly, and for how long.
    fn arrow_launched(&mut self, shooter: u32, target: u32, row: i32, from: Vec3, to: Vec3, seconds: f32);
    /// The arrow is its own object from here ([`super::fly_arrows`] flies it), whatever becomes of the command.
    fn arrow_away(&mut self, arrow: ArrowAway);
}

/// The approach's step (sub-action 4 or 15): the order and the walk's own state, whose countdown the creature's update
/// ticks (+0xCEC, `CCCreature::TickApproachTimer` 0x006A2D10).
#[derive(Clone)]
pub struct AttackApproach {
    pub order: AttackOrder,
    pub approach: Approach,
}

impl std::fmt::Debug for AttackApproach {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        out.debug_struct("AttackApproach")
            .field("order", &self.order)
            .field("begun", &self.approach.begun)
            .finish()
    }
}

/// Which blow a strike step deals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StrikeKind {
    /// Sub-action 1, `CSSubActionHandler::Swing` (0x007A87C0): a melee swing, byte 1.
    Swing,
    /// Sub-action 2, `CSSubActionHandler::ShotPending` (0x007A6490): a shot, byte 0. The exe's step queues the Aim's play
    /// (37), the aim's wait (6) and Fire's play (37) behind it (`QueueAimFireIfSeen` 0x007A4DD0); here they are this
    /// step's own phases, timed by its plan ([`super::plan_shot`]), as the arrow's load and launch are their clips'.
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

use crate::game::commands::{
    SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_SHOT, SUBACTION_SWING, SUBACTION_TURN_ATTACK,
};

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

    /// The step's byte, which keeps it from a soft clear (`AttackPrepare` 0x007A6150: `AddSubAction(1, .., 0, 1, 0)` and
    /// `AddSubAction(0xD, .., 0, 1, 0)`, `AddSubAction(2, .., 0, 0, 0)`).
    pub fn uninterruptible(self) -> bool {
        self != Self::Shot
    }
}

impl AttackApproach {
    /// The exe's type of the step: 15 for a ranged weapon's approach, else 4.
    pub fn number(&self) -> u32 {
        if self.order.ranged.is_some() {
            SUBACTION_APPROACH_OBJECT
        } else {
            SUBACTION_APPROACH_MELEE
        }
    }
}

/// The steps `Commands::AttackStart` (0x00742FD0) adds for its order: the approach (4 or 15) with its timeout the
/// command's float 5, and the preparation (50), each with byte 0 (`PUSH 0` at 0x00743134, 0x007431D4, 0x0074322B).
pub fn attack_steps(order: AttackOrder, timeout: Option<f32>, now: f32) -> Vec<Entry> {
    vec![
        Entry::giving_way(SubAction::AttackApproach(Box::new(AttackApproach {
            order,
            approach: Approach::new(now, timeout),
        }))),
        Entry::giving_way(SubAction::AttackPrepare(order)),
    ]
}

/// A step's failure with `status`: the attacker's ring place let go and the trace told; the runner ends the command with
/// the answer (`ClearCurrentCommand(answer, 1, 1, 0)`, `StepCommands` 0x0073D436).
fn fail(f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32, status: i32) -> Answer {
    f.world.melee.release(object, None);
    let now = host.now();
    host.say(format!("{now:.2} s: object {object} ends its attack: {status}"));
    Answer::Failed(status)
}

/// Where the target stands, none where it is gone or dead: COMMAND_FAILED_TARGET_DESTROYED for every step of the attack.
fn target_place(world: &World, target: u32) -> Option<Vec3> {
    world
        .get(target)
        .filter(|_| !world.creature_dead(target))
        .map(|o| o.position)
}

/// One run of the approach (sub-action 15, `ApproachRanged` 0x007AA200, for a ranged weapon: in range when the target is
/// within its Range, else a walk toward it; sub-action 4, `ApproachMelee` 0x007AA560, else: the target asked for the
/// attacker's place on its melee ring on every run, claiming it, -5 where the ring has no room; in reach is InMeleeReach,
/// the centres within both spaces and 1.2 m and the attacker within 1.25 m of the place; else it walks to the place,
/// found again as the goal moves). Done at the arrival, the attacker stopped (`StopMovement`), so the turn can begin from
/// idle.
pub fn approach_run(
    f: &mut Functions<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    step: &mut AttackApproach,
) -> Answer {
    let AttackOrder { target, ranged, spaces } = step.order;
    // StopClipTravelLeft (0x00A636B0), for the approach's goal tests.
    let stop_left = host.stop_left(f.world, object);
    let Some(there) = target_place(f.world, target) else {
        return fail(f, host, object, crate::game::combat::attack::TARGET_DESTROYED);
    };
    let here = host.here();
    // The approach's first run (flag 0 clear) that does not answer 1 at once draws on the move: `SetWeaponState(creature,
    // int 2 = 1, overlay 1)` (0x007A4F90; ApproachMelee at 0x007AA76E after `InMeleeReach` failed at 0x007AA74D `JZ`,
    // ApproachRanged after its band-and-sight test, before `CheckModalAbilities` and the goal), whatever the move update
    // then finds.
    let first_run = !step.approach.begun;
    let (arrived, goal, draws) = if let Some(range) = ranged {
        // Within the stop distance, and with a line of sight (0x0067C750): the shot's ray, eye to eye, over the level's
        // collision. In the band without one the stop distance is cut by 1 m an update and the walk goes on; once a cut
        // would bring it to both spaces the walk is given up as an arrival: the move update 0x007A9130, called by
        // sub-action 15 (0x007AA200) with flags 7, overwrites its -6 with 1 when the flags' bit 4 is set (0x007A973E,
        // 0x007A9746 `test byte [ebp+0x14], 4`, 0x007A976E), so the approach answers 1 and the attack goes on to its turn
        // and its shot step, which tests the sight again. A creature target: the eye-to-eye ray (mask 0x24, creatures not
        // blocking); a placeable: the placeable branch's ray (mask 4), from the attacker's eye to its place.
        let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, target);
        let sight = host.shot_sight(ray, target);
        // Floats 0 and 1 are the range and both spaces (float 2 = their difference); the band is about the goal, the
        // target's place with `spaces` toward the walker (0x007A6CA0), so a straight approach stops `range` from it.
        let run = Ranged {
            here: here.xy(),
            target: there.xy(),
            most: range,
            least: spaces,
            sight,
            spaces,
            stop_left,
        };
        let arrived = step
            .approach
            .ranged_over(run, || host.ranged_goal(f, object, here.xy(), there, range, spaces));
        // The first run's immediate answer 1 (0x007AA47B) leaves no band chosen.
        let draws = first_run && step.approach.band.is_some();
        (arrived, step.approach.band_goal().unwrap_or(there.xy()), draws)
    } else {
        // The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot` 0x006A8EE0 over the walk
        // grid, its own stamp lifted): none where the ring has no room.
        let Some(place) = crate::game::combat::melee_ring::melee_place(f, host.grid(), object, target, spaces) else {
            return fail(f, host, object, NO_SPACE);
        };
        // A later run of `ApproachMelee` (flag 0 set: `GetFlag(0)`, 0x007AA684 `JNZ 0x007aa86d`) fails -8 for a creature
        // whose effects forbid its movement (0x007AA870 `CALL GetEffectsFlags`, 0x007AA875 `TEST AL, 0x1`, 0x007AA877 `JZ`,
        // 0x007AA879 `MOV EAX, 0xfffffff8`), after the ring's place is asked (0x007AA64E); `ApproachRanged` has no such test.
        if step.approach.begun && crate::game::combat::attack::swing::movement_disabled(f, object) {
            return fail(f, host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED);
        }
        // Slot 33 (InMeleeReach) is asked at the first run, and on later runs only of a target that is no creature
        // (0x007AA893); a creature's approach ends by the band of its place alone (the move update's WithinBand of the
        // place, 0x007A9130). InMeleeReach is only the early way out (0x007AA749 on the first run, 0x007AA8CF before each
        // re-path): a wolf's place (0.6 of its `MeleeRingOffset` 0.4 in the stand radius) lies outside InMeleeReach by
        // design, and the swing's InStrikingReach, a metre wider, lets the blow land from there (DAOLib dev/TURN_BASED.md).
        let in_reach = crate::game::approach::reach_asked(f.world, step.approach.begun, target)
            && crate::game::combat::melee_ring::in_melee_reach(f, object, target, place);
        let arrived = in_reach || crate::game::combat::melee_ring::on_place(here.xy(), place);
        (arrived, place, first_run && !in_reach)
    };
    if draws {
        // `SetWeaponState(creature, 1, overlay 1)` (0x007A4F90): weapons not drawn are drawn over the legs (row 108 at a
        // 3.0 blend), or with no such clip the combat trees taken at once; drawn, its guards.
        host.overlay_stance(f.world, object, true);
    }
    if arrived {
        host.stop_movement();
        return Answer::Done;
    }
    // The approach's walk: a melee approach runs on a long path (flag 1 set), a ranged one only in combat
    // (`Commands::AttackStart` 0x00742FD0). A melee attack's approach is `ApproachMelee` (sub-action 4), its look-ahead only
    // toward a creature.
    let melee = ranged.is_none();
    let look_ahead = melee
        && f.world
            .get(target)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    match host.walk(f.world, &mut step.approach, object, goal, look_ahead, stop_left, melee) {
        Some(status) => fail(f, host, object, status),
        None => Answer::GoingOn,
    }
}

/// `CSSubActionHandler::AttackPrepare` (sub-action 50, 0x007A6150), its one run: -7 for a target gone or with no health
/// left (`ForScript_IsDead` 0x00695300 at 0x007A61D5, a placeable as a creature); then `SetWeaponState(attacker, 1,
/// overlay 0)` (0x007A4F90): weapons not drawn get the standing draw put in front (sub-action 48 on fresh data asking a
/// draw, byte 1: `AddSubAction(0x30, .., 1, 1, 0)`), drawn ones have only the combat trees follow; then, for a ranged
/// weapon's attack (its int 1, the start's choice), the turn and the shot (39 and 2); for a melee attacker with
/// `HasTurnAttacks` and its target 45 to 135 degrees off its facing now, the side turn attack alone (13, 0x007A62C4); else
/// the turn and the swing (39 and 1). Done.
pub fn prepare_run(f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32, order: AttackOrder) -> Answer {
    let target = order.target;
    if f.world.get(target).is_none() || f.world.is_dead(target) {
        return fail(f, host, object, crate::game::combat::attack::TARGET_DESTROYED);
    }
    let mut steps = Vec::new();
    let drawn = f
        .world
        .get(object)
        .is_some_and(crate::world::creature::drawn_weapons::weapons_drawn);
    if drawn {
        // As asked: only the combat trees follow, under the guards at 0x007A509F and 0x007A50CC.
        host.full_stance(f.world, object, true);
    } else {
        let now = host.now();
        host.say(format!("{now:.2} s: object {object} draws before its swing"));
        steps.push(Entry::new(
            SubAction::DrawOrSheathe {
                begun: false,
                on: DrawOn::Draw,
            },
            true,
        ));
    }
    let strike = |kind: StrikeKind| {
        Entry::new(
            SubAction::Strike(Box::new(Strike {
                kind,
                order,
                swing: None,
            })),
            kind.uninterruptible(),
        )
    };
    let turn = Entry::giving_way(SubAction::AttackTurn { order, turning: false });
    if order.ranged.is_some() {
        steps.extend([turn, strike(StrikeKind::Shot)]);
    } else if crate::game::combat::attack::swing::turn_attack_wanted(f, object, target) {
        steps.push(strike(StrikeKind::TurnAttack));
    } else {
        steps.extend([turn, strike(StrikeKind::Swing)]);
    }
    if let Some(o) = f.world.get_mut(object) {
        for step in steps {
            o.sub_actions.push(step);
        }
    }
    Answer::Done
}

/// One run of the turn to face the target (sub-action 39, `TurnToObject` 0x007A69E0 through `TurnToward` 0x007A51F0,
/// [`turn_to_face`], the same turn a use's is): its goal the target's position for a ranged weapon, else its strike point
/// as seen from the attacker ([`crate::game::combat::attack::turn_toward::turn_goal`], none failing -1); each run gives the
/// movement controller the way to the target where it now is, so the turn follows a moving target, made unit first
/// (0x007A6AB5); going on while the angle is over a degree, -8 with the effects' bit 2.
pub fn turn_run(
    f: &mut Functions<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    order: AttackOrder,
    turning: &mut bool,
) -> Answer {
    if target_place(f.world, order.target).is_none() {
        return fail(f, host, object, crate::game::combat::attack::TARGET_DESTROYED);
    }
    let Some(goal) = crate::game::combat::attack::turn_toward::turn_goal(f, object, order.target) else {
        return fail(f, host, object, crate::game::combat::attack::FAILED);
    };
    let way = crate::game::combat::attack::turn_toward::turn_to_object_way(goal, host.here());
    match turn_to_face(f, host, object, way, turning) {
        TurnRun::Disabled => fail(f, host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED),
        TurnRun::Turning => Answer::GoingOn,
        TurnRun::Done => Answer::Done,
    }
}

/// One run of the blow's step: its first sets it up (COMMAND_PENDING asked of the scripts, or the command's forced
/// result taken, then the swing's clip, the shot's plan or the side clip), its later ones carry it on until its time is
/// out. Its length, milliseconds, is written for a save (`SubAction` +0x14).
pub fn strike_run(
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
                if target_place(f.world, target).is_none() {
                    return fail(f, host, object, crate::game::combat::attack::TARGET_DESTROYED);
                }
                // The pending step (COMMAND_PENDING asked of the scripts, or the command's forced result taken).
                let ranged = step.kind == StrikeKind::Shot;
                match crate::game::combat::attack::swing::attack_pending(f, object, target, ranged) {
                    Err(status) => Err(status),
                    Ok(swing) if ranged => shoot(f, host, object, target, swing),
                    Ok(swing) => melee_swing(f, host, object, target, swing),
                }
            }
        };
        return match set_up {
            Err(status) => fail(f, host, object, status),
            Ok(None) => Answer::Done,
            Ok(Some(swing)) => {
                *length_ms = ((swing.until - now) * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
                step.swing = Some(swing);
                Answer::GoingOn
            }
        };
    };
    // A shot's aim wait, each run until it is over (`CSSubActionHandler::AimWait` 0x007A2410): the cone is measured from
    // the shooter's orientation vector. An attack keeps no point to aim at beside its target.
    if s.aim_wait.is_some_and(|(from, to)| now >= from && now < to) {
        let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, target);
        let failure = aim_wait_failure(
            f.world,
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
            return fail(f, host, object, status);
        }
    }
    // The swing's later runs (`CSSubActionHandler::Swing` 0x007A87C0) test the attacker first, as its first did: dead
    // (-1, 0x007A8820) or its effects' bit 4 (-8, 0x007A8830), before the wait (0x007A8867), so no blow left lands.
    if step.kind == StrikeKind::Swing
        && let Some(status) = crate::game::combat::attack::swing::swing_run_failure(f, object)
    {
        return fail(f, host, object, status);
    }
    swinging(f, host, object, target, s)
}

/// The swing or the shot under way: a shot's clips' steps, its arrow's load and launch and its planned blow, then done at
/// the swing's time. A melee swing's blows and its target's evade are not struck here: they are its clip's impact and
/// reaction events, handed out in the client pass (`animation/clip_events.rs`).
fn swinging(f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32, target: u32, s: &mut SwingState) -> Answer {
    let now = host.now();
    // A shot's planned times are the animation's: it does not advance while the creature is out of the scene (the band
    // pass's show distance), so they wait for its return, while the command's own time goes on.
    s.wait_for_scene(crate::world::objects::scene::away(f.world, object));
    while let Some(&(at, row, repeat, blend)) = s.steps.first()
        && now >= at
    {
        s.steps.remove(0);
        host.play(row, repeat, blend);
    }
    // Made at the shot's ProjectileLoad and held at the hand until it leaves (0x007E6F70; HideLaunch, the alpha 0 while
    // held, is off for arrows and bolts).
    if let Some(shot) = s.shot.as_mut()
        && !shot.launched
        && shot.load_at.is_some_and(|t| now >= t)
        && now < shot.launch_at
    {
        if !shot.held {
            // `OnAnimEventProjectileLoad` (0x006B6F60): the main hand's record handed to the projectile (the shot's own
            // `swing.hands`, 0x006B7212..0x006B7237) and the caster's reset to {0, -1, -1} (0x006B723A..0x006B724E), so a
            // later impact event of the shooter's finds no attack; then the made projectile queued and the look-at's
            // loaded set on.
            if let Some(o) = f.world.get_mut(object) {
                o.creature.attack.hands[0] = crate::game::combat::attack::combat_data::Hand::RESET;
                o.creature.loaded.on_anim_event_projectile_load(shot.key);
            }
            // What the load writes for the hold: the main hand's `ProjectileOffset` (+0x4F0, 0x006B70DD) and the
            // ammunition's `ITEM_CRUST` (+0x4AC, 0x006B7101).
            shot.offset = f.weapon_projectile_offset(object);
            shot.crust = f.weapon_projectile_crust(object);
            // The load's end (`CProjectileManager::StartProjectile` 0x00679B10): the hook it will stick to, by the
            // attack's result (`PickTargetHook` 0x006797D0, the C runtime's rand). An attack has no cast record's hook.
            let result = s.swing.hands[0].result;
            let world = &mut *f.world;
            shot.hook =
                crate::game::combat::projectile_manager::start_hook(true, world.get(target).is_some(), None, || {
                    crate::game::combat::projectile_manager::pick_target_hook(result, || world.random.crt_rand())
                });
        }
        shot.held = true;
        let at = crate::game::effects::projectiles::attach_to_hold_node(shot.offset);
        host.arrow_held(object, shot.key, shot.row, at, shot.crust);
    }
    if s.shot
        .as_ref()
        .is_some_and(|shot| !shot.launched && now >= shot.launch_at)
        && let Some(mut shot) = s.shot.take()
    {
        shot.launched = true;
        shot.last = now;
        // `RaiseProjectileLaunched` (0x006AFA40): the look-at's byte cleared, the oldest queued projectile popped.
        if let Some(o) = f.world.get_mut(object) {
            o.creature.loaded.launched();
        }
        // `Launch` (0x007E80E0): the held model's world place, the hold node's with the model's place in it
        // (`AttachToHoldNode` 0x007E6F70's (0, 0, offset)), and its world turn, the node's
        // ([`crate::game::combat::projectile::Flying::released_from`]).
        shot.arrow = f.world.get(object).map(|o| match o.creature.prop01 {
            Some((node, turn)) => crate::game::combat::projectile::Flying::released_from(node, turn, shot.offset),
            None => crate::game::combat::projectile::Flying::new(o.position + Vec3::Z * ARROW_LAUNCH_HEIGHT),
        });
        let mut impact = s.impacts.pop().unwrap_or(Impact {
            at: now,
            hand: None,
            main_hand: true,
            done: false,
        });
        // A miss (result 3 alone) is retargeted at the release (0x007E822A -> `ScatterMissAim` 0x007E76D0): a fixed point
        // past the target. The aim it scatters from is `GetDestination`'s (0x007E76E4), the arrow's own hook first.
        let usual_aim = arrow_aim_of(f.world, target, &mut shot.hook);
        if s.swing.hands[0].result == crate::game::combat::attack::RESULT_MISS
            && let (Some(arrow), Some(aim)) = (shot.arrow.as_mut(), usual_aim)
        {
            shot.miss = Some(crate::game::combat::projectile::scatter_miss_aim(
                &mut f.world.random,
                arrow,
                shot.flight.as_ref(),
                aim,
            ));
            // The impact comes when the arrow stops, not at the planned time.
            impact.at = f32::INFINITY;
        }
        // Projectile Fire spends a real arrow and makes ammunition where the slot is empty.
        crate::game::items::shot_fired(f, object);
        let at = |id: u32| f.world.get(id).map(|o| o.position + Vec3::Z * PROJECTILE_HEIGHT);
        if let (Some(from), Some(to)) = (at(object), at(target)) {
            host.arrow_launched(object, target, shot.row, from, to, shot.seconds);
        }
        host.arrow_away(ArrowAway {
            target,
            swing: s.swing.clone(),
            impact,
            shot,
        });
    }
    // The blow of a shot whose weapon has no projectile, at its planned time (an arrow's is the arrow's own).
    for i in 0..s.impacts.len() {
        if s.shot.is_some() || s.impacts[i].done || now < s.impacts[i].at {
            continue;
        }
        s.impacts[i].done = true;
        // ATTACK_IMPACT for every hand of the records it was loosed with, and the weapons' on-hit events.
        let results = strike(f, object, target, &s.swing, false);
        host.say(format!("{now:.2} s: object {object} strikes {target}: {results:?}"));
    }
    if now >= s.until {
        host.say(format!("{now:.2} s: object {object}'s blow at {target} is over"));
        return Answer::Done;
    }
    Answer::GoingOn
}

/// `CSSubActionHandler::AttackPendingTurn` (sub-action 13, 0x007A3440,
/// [`crate::game::combat::attack::turn_toward::attack_pending_turn`]): COMMAND_PENDING, then the side clip (179 right, 180
/// left) played as sub-action 37 with its flag 2 and the yaw it turns to (float 2), the placement's share 0.25 (float 1,
/// which `PlayAnimation` hands `ApplyAnimationPlacement`): the clip's root motion eases the facing there
/// (`ApplyAnimationPlacement` 0x007A3370). Its blows are the clip's AttackImpact events, as a swing's; no reach, elevation
/// or sight is tested, and the command's forced result is not passed to it. The step's time is the row's
/// `AnimationStepLength` (0x006957A0, `PlayAnimation` 0x007A4390 with flags 3 and 4 clear: the clip and what it runs on
/// into up to the first loop).
fn pending_turn(
    f: &mut Functions<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    target: u32,
) -> Result<Option<SwingState>, i32> {
    let now = host.now();
    let turn = crate::game::combat::attack::turn_toward::attack_pending_turn(f, object, target)?;
    let swing = f.world.get(object).map_or_else(Swing::default, |o| Swing {
        hands: o.creature.attack.hands,
        duration: o.creature.attack.duration,
        aim_loop: o.creature.attack.aim_loop,
        left: false,
    });
    if host.clip(turn.clip).is_none() {
        // No clip for the row: `CSSubActionHandler::PlayAnimation` 0x007A4390 answers -3 (`return 0xfffffffd` at its
        // `HasAnimName` test), the command fails.
        return Err(crate::game::combat::attack::swing::PLAY_REFUSED);
    }
    let seconds = host.step_seconds(f.world, object, turn.clip);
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
    let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
    host.say(format!(
        "{now:.2} s: object {object} turn-attacks {target}: {results:?}, row {}, to {:.0} degrees",
        turn.clip, turn.facing
    ));
    Ok(Some(SwingState {
        swing,
        is_swing: false,
        melee: true,
        impacts: Vec::new(),
        until: now + seconds,
        steps: Vec::new(),
        aim_wait: None,
        shot: None,
        away: crate::world::objects::scene::away(f.world, object),
    }))
}

/// The swing (`CSSubActionHandler::Swing` 0x007A87C0) once COMMAND_PENDING has answered or the command forces a result:
/// the clip picked by the merged result and the hands' mask ([`crate::game::combat::attack::swing::swing_key`]; a result
/// of 0 plays nothing and the swing is over at once, with no blow), played as `PlayAttackAnimationRow` (0x006A41A0) times
/// it; then the lunge to the attacker's ring place ([`crate::game::combat::attack::swing::swing_lunge`]), whose ring with
/// no room fails the swing -5 with its clip begun.
fn melee_swing(
    f: &mut Functions<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    target: u32,
    swing: Swing,
) -> Result<Option<SwingState>, i32> {
    let now = host.now();
    // GetSwingResults reads the creature's weapon style as it is now (GetWeaponStyle 0x006A3C30), not the one its figure
    // was built with: a creature that switched weapon sets swings as the set it holds. A bare model, with nothing
    // equipped in the world, is taken in the style it was built in.
    let style = f.world.get(object).map_or(0, |o| {
        if !o.equipped.is_empty() {
            crate::world::creature::drawn_weapons::weapon_style(o)
        } else if host.built_dual_wield() {
            STYLE_DUAL_WEAPONS
        } else {
            0
        }
    });
    let forced = crate::game::combat::attack::swing::forced_result(f.world, object);
    let (result, mask) = crate::game::combat::attack::swing::swing_key(&swing, forced, style);
    if result == 0 {
        // No animation, +0x14 = 0 and flag 0 left clear: `RemainingMs` < 1 answers 1 at once (0x007A8A7F -> 0x007A8BB0).
        host.say(format!(
            "{now:.2} s: object {object}'s swing at {target} merges to no result: no clip"
        ));
        return Ok(None);
    }
    // The row of table 104 for the merged result and the hands that struck, never the attacker's last for that key
    // (`PickNonRepeating` 0x00A3AFE0, the call at 0x007A8A2D).
    let World { swing_rows, random, .. } = &mut *f.world;
    let row = swing_rows.pick(f.data, object, result, mask, random);
    // `HasAnimation(row)` else Attack v1 (0x006A41A0).
    let row = if host.clip(row).is_some() { row } else { ATTACK_SWING };
    let clip = host.clip(row);
    // Its time, speed and fade in, as the swing's play call works them out (0x006A41A0,
    // [`crate::game::combat::attack::swing::swing_timing`]).
    let timing = crate::game::combat::attack::swing::swing_timing(swing.duration, clip, SWING_SECONDS);
    let (seconds, speed) = (timing.seconds, timing.speed);
    match clip {
        Some(_) => host.play_at(row, speed, timing.fade),
        None => host.play_pause(),
    }
    // The lunge, after the play (0x007A8A8E), only for a swing of some time (0x007A8A88 `JLE` past it): to the attacker's
    // ring place, at the space 0.0.
    if seconds > 0.0 {
        let lunge = crate::game::combat::melee_ring::with_own_stamp_lifted(host.grid(), object, |grid| {
            crate::game::combat::attack::swing::swing_lunge(f, object, target, &|p| {
                crate::game::combat::melee_ring::ring_fits(grid, p, 0.0)
            })
        })?;
        if let Some(to) = lunge {
            host.say(format!("{now:.2} s: object {object} lunges to {to:.2?}"));
            host.lunge(object, to, speed);
        }
    }
    // The blow lands when the clip's AttackImpact event is handed out (`animation/clip_events.rs`): a creature that plays
    // no clip for the row strikes nothing.
    let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
    host.say(format!(
        "{now:.2} s: object {object} swings at {target}: {results:?} as {result} (forced {forced}) for {seconds:.2} s, row {row}"
    ));
    Ok(Some(SwingState {
        swing,
        is_swing: true,
        melee: true,
        impacts: Vec::new(),
        until: now + seconds,
        steps: Vec::new(),
        aim_wait: None,
        shot: None,
        away: crate::world::objects::scene::away(f.world, object),
    }))
}

/// A ranged attacker's shot once in range and the scripts have answered (the attack's sub-action 2, `ShotPending`
/// 0x007A6490, then the steps `0x007A4DD0` queues, DAOLib src/dao/Animation.cpp), only where `Combat::LineOfSight`
/// (0x0067C750, no start point given) sees the target: unseen, nothing is queued and the step is done, the command with no
/// sub-actions left ending with success at the next step (StepCommands 0x0073D320), no shot made. Seen: `Aim` (249) for
/// the scripts' attack time where they set one (SetAttackDuration, for a humanoid), else at its own length; the aim wait,
/// SetAimLoopDuration's seconds; then `Fire` (243) at its own length and its Withdraw, with which the step ends. The arrow
/// is made at the load event and leaves at Fire's ProjectileFire event as its own object ([`super::fly_arrows`]), its
/// blow landing when it arrives, after the command if need be.
fn shoot(
    f: &mut Functions<'_>,
    host: &mut dyn AttackHost,
    object: u32,
    target: u32,
    swing: Swing,
) -> Result<Option<SwingState>, i32> {
    let now = host.now();
    let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, target);
    if !host.shot_sight(ray, target) {
        host.say(format!("{now:.2} s: object {object} does not see {target}: no shot"));
        return Ok(None);
    }
    // A cast or shot clip's events as the host has them: the projectile's load (9) second, its launch (10) third.
    let (load, launch) = (1, 2);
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
        swing.duration,
        swing.aim_loop,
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
    // The projectile's flight (prj_base's, the weapon's projectile) from the launch to the blow.
    let flight = crate::game::combat::attack::reach::ranged_flight_seconds(f, object, target);
    let row = crate::game::combat::attack::reach::ranged_projectile(f, object);
    let arrow_flight = crate::game::combat::attack::reach::ranged_flight(f, object);
    match host.clip(AIM) {
        Some(_) => host.play_at(AIM, aim_speed, None),
        None => host.play_pause(),
    }
    let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
    host.say(format!(
        "{now:.2} s: object {object} shoots at {target}: {results:?}, aim {aim_seconds:.2} s, wait {wait:.2} s, fire {fire_seconds:.2} s"
    ));
    // A weapon with no projectile row looses nothing: its blow lands at the planned time, within the command.
    let impact_at = fire_at + launched + flight;
    let until = if row.is_some() {
        fire_at + fire_seconds
    } else {
        (fire_at + fire_seconds).max(impact_at)
    };
    Ok(Some(SwingState {
        swing,
        is_swing: false,
        melee: false,
        impacts: vec![Impact {
            at: impact_at,
            hand: None,
            main_hand: true,
            done: false,
        }],
        until,
        steps,
        away: crate::world::objects::scene::away(f.world, object),
        aim_wait: Some((now + aim_seconds, fire_at)),
        shot: row.map(|row| Shot {
            row,
            launch_at: fire_at + launched,
            key: (fire_at + launched).to_bits(),
            seconds: flight,
            launched: false,
            flight: arrow_flight,
            arrow: None,
            last: 0.0,
            arrived: false,
            stuck: None,
            miss: None,
            load_at,
            held: false,
            offset: 0.0,
            crust: 0,
            hook: None,
        }),
    }))
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::carrier::recorded::Recorded;
    use crate::game::carry_out::sub_actions::{Runs, run_current_command};
    use crate::game::carry_out::{Entry, SubAction, SubActionList};
    use crate::game::commands::ATTACK;
    use crate::game::commands::CommandData;
    use crate::world::state::object::ObjectType;

    impl AttackHost for Recorded {
        fn stop_movement(&mut self) {
            self.asked.push("stop_movement");
        }
        fn play_at(&mut self, row: i32, speed: f32, _fade: Option<f32>) {
            self.asked.push("play_at");
            self.played.push(row);
            self.playing = Some((row, self.now, speed));
        }
        fn play_pause(&mut self) {
            self.asked.push("play_pause");
        }
        fn built_dual_wield(&self) -> bool {
            false
        }
        fn step_seconds(&self, _world: &World, _object: u32, row: i32) -> f32 {
            self.clips.get(&row).copied().unwrap_or(0.0)
        }
        fn lunge(&mut self, _object: u32, to: Vec3, _rate: f32) {
            self.lunges.push(to);
        }
        fn placed(&mut self, _object: u32, row: i32, seconds: f32, placement: Placement) {
            self.placed.push((row, seconds, placement));
        }
        fn arrow_held(&mut self, _shooter: u32, key: u32, _row: i32, at: Vec3, crust: i32) {
            self.held.push(key);
            self.held_at.push((at, crust));
        }
        fn arrow_launched(&mut self, _shooter: u32, _target: u32, _row: i32, from: Vec3, to: Vec3, _seconds: f32) {
            self.launched.push((from, to));
        }
        fn arrow_away(&mut self, arrow: ArrowAway) {
            self.away.push(arrow);
        }
    }

    /// The attacker's side of the runner for these tests: its attack's steps over the recorded host, the standing draw
    /// (48) as long as the host's `stance` (none: done at once).
    struct Attacker<'r, 'f> {
        f: &'r mut Functions<'f>,
        host: &'r mut Recorded,
        object: u32,
    }

    impl Runs for Attacker<'_, '_> {
        fn world(&mut self) -> &mut World {
            self.f.world
        }

        fn run(&mut self, entry: &mut Entry) -> Answer {
            let Entry {
                action,
                spent_ms,
                length_ms,
                ..
            } = entry;
            let (f, host, object) = (&mut *self.f, &mut *self.host, self.object);
            match action {
                SubAction::AttackApproach(step) => approach_run(f, host, object, step),
                SubAction::AttackPrepare(order) => prepare_run(f, host, object, *order),
                SubAction::AttackTurn { order, turning } => turn_run(f, host, object, *order, turning),
                SubAction::Strike(strike) => strike_run(f, host, object, strike, length_ms),
                SubAction::DrawOrSheathe { begun, .. } if !*begun => {
                    *begun = true;
                    host.asked.push("draw");
                    match host.stance {
                        Some(seconds) => {
                            *length_ms = (seconds * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
                            Answer::GoingOn
                        }
                        None => Answer::Done,
                    }
                }
                SubAction::DrawOrSheathe { .. } if *spent_ms < *length_ms => Answer::GoingOn,
                SubAction::DrawOrSheathe { .. } => Answer::Done,
                _ => Answer::GoingOn,
            }
        }
    }

    /// The attacker's step at the clock's `now` (`host.now` moved there; the step's milliseconds the time since, at least a
    /// frame's): its list run as `StepCommands` (0x0073D320) runs it, a failure ending the command. The runner's answer.
    fn step(f: &mut Functions<'_>, host: &mut Recorded, attacker: u32, now: f32) -> Answer {
        /// A frame's milliseconds, the least a step is told.
        const FRAME_MS: i32 = 16;
        let ms = ((now - host.now) * crate::ai::ai_slice::MS_PER_SECOND).round() as i32;
        host.now = now;
        let mut runs = Attacker {
            f: &mut *f,
            host,
            object: attacker,
        };
        let answer = run_current_command(&mut runs, attacker, ms.max(FRAME_MS));
        if let Answer::Failed(status) = answer {
            f.world.complete(attacker, status);
        }
        answer
    }

    /// Where the tests' attacker stands: the middle of [`open_ground`].
    const HERE: Vec3 = Vec3::new(10.0, 10.0, 0.0);

    /// A walk grid of open ground, 20 m a side in half-metre cells.
    fn open_ground() -> crate::ai::pathfinding::grid::WalkGrid {
        let side = 40;
        crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; (side * side) as usize], side)
    }

    /// A host whose body stands at [`HERE`].
    fn host() -> Recorded {
        Recorded {
            here: HERE,
            ..Recorded::default()
        }
    }

    /// An attacker at [`HERE`] with an attack at a target a metre along +x under way, the command forcing `forced` as its
    /// result (0 for none), its list the steps `AttackStart` (0x00742FD0) adds; and the attack's order.
    fn attacking(world: &mut World, forced: i32) -> (u32, u32, AttackOrder) {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let attacker = world.add(ObjectType::Creature, "attacker", "", area, HERE);
        let target = world.add(ObjectType::Creature, "target", "", area, HERE + Vec3::X);
        world.add_command(
            attacker,
            CommandData {
                kind: ATTACK,
                ints: vec![forced],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(attacker, None);
        let order = super::super::attack_start(&Functions::new(world), attacker, target).expect("an attack begins");
        list(world, attacker, attack_steps(order, None, 0.0));
        (attacker, target, order)
    }

    /// The attacker's list made these steps.
    fn list(world: &mut World, attacker: u32, steps: Vec<Entry>) {
        world.get_mut(attacker).unwrap().sub_actions = SubActionList::of(steps);
    }

    /// The attack's list past its approach: its preparation alone (the approach answered 1).
    fn approached(world: &mut World, attacker: u32, order: AttackOrder) {
        list(
            world,
            attacker,
            vec![Entry::giving_way(SubAction::AttackPrepare(order))],
        );
    }

    /// The attack's list at its blow of `kind`, set up as `swing` gives it (none: not yet run).
    fn at_blow(world: &mut World, attacker: u32, order: AttackOrder, kind: StrikeKind, swing: Option<SwingState>) {
        list(
            world,
            attacker,
            vec![Entry::new(
                SubAction::Strike(Box::new(Strike { kind, order, swing })),
                kind.uninterruptible(),
            )],
        );
    }

    /// The blow on the attacker's list, set up.
    fn blow(world: &World, attacker: u32) -> &SwingState {
        world
            .get(attacker)
            .unwrap()
            .sub_actions
            .entries()
            .iter()
            .find_map(|e| match &e.action {
                SubAction::Strike(strike) => strike.swing.as_ref(),
                _ => None,
            })
            .expect("a blow set up")
    }

    /// The types of the steps on the attacker's list.
    fn steps(world: &World, attacker: u32) -> Vec<u32> {
        world
            .get(attacker)
            .unwrap()
            .sub_actions
            .entries()
            .iter()
            .map(|e| e.action.number())
            .collect()
    }

    /// A melee swing under way for two seconds, the main hand's record `result` at `target`.
    fn swinging(target: u32, result: i32) -> SwingState {
        let mut swing = Swing::default();
        swing.hands[0].result = result;
        swing.hands[0].target = target;
        SwingState {
            swing,
            is_swing: true,
            melee: true,
            impacts: Vec::new(),
            until: 2.0,
            steps: Vec::new(),
            aim_wait: None,
            shot: None,
            away: 0.0,
        }
    }

    fn current_kind(world: &World, object: u32) -> Option<i32> {
        world.get(object).unwrap().current.as_ref().map(|c| c.kind)
    }

    /// `AttackStart` (0x00742FD0) adds the approach (4 for a melee weapon) and the preparation (50), both giving way to a
    /// soft clear (byte 0); `AttackPrepare` (0x007A6150) then adds the draw (48, byte 1) in front of the turn (39, byte 0)
    /// and the swing (1, byte 1) for a creature whose weapons are not drawn.
    #[test]
    fn an_attacks_steps_are_the_exes_with_their_bytes() {
        let mut world = World::default();
        let (attacker, _, order) = attacking(&mut world, 1);
        let bytes = |world: &World| -> Vec<(u32, bool)> {
            let o = world.get(attacker).unwrap();
            o.sub_actions
                .entries()
                .iter()
                .map(|e| (e.action.number(), e.uninterruptible))
                .collect()
        };
        assert_eq!(bytes(&world), [(4, false), (50, false)]);
        approached(&mut world, attacker, order);
        let mut host = Recorded {
            stance: Some(1.0),
            ..host()
        };
        let mut f = Functions::new(&mut world);
        assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::GoingOn);
        // The draw ran (taken out, put back at the front): 48 waits before 39 and 1.
        assert_eq!(bytes(f.world), [(48, true), (39, false), (1, true)]);
    }

    /// `AttackPrepare` (0x007A6150) and the approach before it fail -7 for a target gone: the command is ended with that
    /// status.
    #[test]
    fn an_attack_whose_target_is_gone_ends_target_destroyed() {
        let mut world = World::default();
        let (attacker, target, _) = attacking(&mut world, 0);
        world.destroy(target);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        let destroyed = crate::game::combat::attack::TARGET_DESTROYED;
        assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::Failed(destroyed));
        assert!(host.lines.last().unwrap().ends_with(&format!(": {destroyed}")));
        assert_eq!(current_kind(f.world, attacker), None);
    }

    /// The approach's move update ends the attack with its status (0x007A9130's answer other than 0 or 1), and goes on
    /// while it answers 0; the first run that does not arrive draws over the legs (`SetWeaponState` 0x007A4F90 with its
    /// overlay, the call at 0x007AA76E).
    #[test]
    fn an_attack_out_of_reach_draws_on_the_move_and_walks_until_the_walk_ends() {
        let mut world = World::default();
        let (attacker, target, _) = attacking(&mut world, 0);
        world.get_mut(target).unwrap().position = HERE + Vec3::X * 6.0;
        let mut host = Recorded {
            grid: Some(open_ground()),
            ..host()
        };
        let mut f = Functions::new(&mut world);
        assert_eq!(
            step(&mut f, &mut host, attacker, 0.0),
            Answer::GoingOn,
            "{:?}",
            host.lines
        );
        assert_eq!(host.asked, ["overlay_stance", "walk"]);
        assert_eq!(steps(f.world, attacker), [4, 50]);
        host.walk_ends = Some(crate::game::approach::TIMEOUT);
        assert_eq!(
            step(&mut f, &mut host, attacker, 0.1),
            Answer::Failed(crate::game::approach::TIMEOUT)
        );
        assert!(
            host.lines
                .last()
                .unwrap()
                .ends_with(&format!(": {}", crate::game::approach::TIMEOUT))
        );
    }

    /// `AttackPrepare` (0x007A6150) puts the standing draw in front (sub-action 48), and the turn and the swing wait for
    /// it; it runs once. Then the turn to face (0x007A51F0) holds the command while the angle is over a degree, and the
    /// swing follows the run that finds it within one.
    #[test]
    fn an_attack_in_reach_waits_for_its_draw_then_turns_then_swings() {
        let mut world = World::default();
        let (attacker, _, order) = attacking(&mut world, 1);
        approached(&mut world, attacker, order);
        let mut host = Recorded {
            stance: Some(1.0),
            grid: Some(open_ground()),
            ..host()
        };
        host.clips.insert(ATTACK_SWING, 2.0);
        let mut f = Functions::new(&mut world);
        assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::GoingOn);
        assert_eq!(host.asked, ["draw"]);
        assert_eq!(step(&mut f, &mut host, attacker, 0.5), Answer::GoingOn);
        assert_eq!(host.asked, ["draw"], "the draw is waited for");
        // The draw over with the step's last milliseconds: what follows it waits for the next step (0x0073CB60).
        assert_eq!(step(&mut f, &mut host, attacker, 1.0), Answer::Done);
        assert_eq!(steps(f.world, attacker), [39, 1]);
        // The body faces +y and the target is along +x, so the controller is given the way.
        assert_eq!(step(&mut f, &mut host, attacker, 1.0), Answer::GoingOn);
        assert_eq!(host.asked, ["draw", "turn_toward"]);
        assert_eq!(steps(f.world, attacker), [39, 1]);
        // Within a degree: the goal is let go and the forced result swings, the clip less its fade of a fifth.
        host.asked.clear();
        assert_eq!(
            step(&mut f, &mut host, attacker, 1.0),
            Answer::GoingOn,
            "{:?}",
            host.lines
        );
        assert_eq!(host.asked, ["turn_toward", "turn_done", "play_at"]);
        assert_eq!(host.played, [ATTACK_SWING]);
        let swing = blow(f.world, attacker);
        assert!(swing.is_swing && swing.melee);
        assert!((swing.until - (1.0 + 1.6)).abs() < 1e-6, "{}", swing.until);
    }

    /// apr_base (2): row 47 has `HasTurnAttacks` set (the ogre's), every other row clear.
    const OGRE: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (crate::TABLE_APPEARANCE, "HasTurnAttacks", 47, 1),
            (crate::TABLE_APPEARANCE, "HasTurnAttacks", crate::test_support::ANY, 0),
        ],
        ..crate::test_support::Tables::NONE
    };

    /// An attacker of `appearance` at [`HERE`] facing +y, in reach of its target a metre along +x (90 degrees off: a side
    /// target), its list past the approach; its command result 1, as `COMMAND_PENDING` leaves it for the side turn attack.
    fn in_reach(world: &mut World, appearance: i32) -> (u32, u32, AttackOrder) {
        let (attacker, target, order) = attacking(world, 1);
        let a = world.get_mut(attacker).unwrap();
        a.appearance = appearance;
        a.command_result = 1;
        crate::test_support::set_health(world, target, 10.0);
        approached(world, attacker, order);
        (attacker, target, order)
    }

    /// A host with clips for both side turns and the swing, and a standing draw of `stance` seconds (none: nothing drawn).
    fn reach_host(stance: Option<f32>) -> Recorded {
        let mut host = Recorded {
            stance,
            grid: Some(open_ground()),
            ..host()
        };
        for row in [
            crate::game::combat::attack::turn_toward::PENDING_TURN_RIGHT,
            crate::game::combat::attack::turn_toward::PENDING_TURN_LEFT,
            ATTACK_SWING,
        ] {
            host.clips.insert(row, 2.0);
        }
        host
    }

    fn side_turned(host: &Recorded) -> bool {
        host.played.iter().any(|&r| {
            r == crate::game::combat::attack::turn_toward::PENDING_TURN_RIGHT
                || r == crate::game::combat::attack::turn_toward::PENDING_TURN_LEFT
        })
    }

    /// `AttackPrepare` (0x007A6150) fails -7 (0x007A646F) for a target that is dead (`ForScript_IsDead`, health at or below 0,
    /// 0x007A61DC) before the draw (0x007A61EA) or any sub-action: the command ends, nothing is drawn, turned or played.
    #[test]
    fn attack_prepare_0x007a6150_fails_a_dead_target_before_drawing() {
        let mut world = World::default();
        let (attacker, target, _) = in_reach(&mut world, 47);
        crate::test_support::set_health(&mut world, target, 0.0);
        let mut host = reach_host(Some(1.0));
        let mut f = Functions::new(&mut world);
        f.data = Some(&OGRE);
        let destroyed = crate::game::combat::attack::TARGET_DESTROYED;
        assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::Failed(destroyed));
        assert!(host.asked.is_empty() && host.played.is_empty());
        assert!(host.lines.last().unwrap().ends_with(&format!(": {destroyed}")));
    }

    /// The dead test is `ForScript_IsDead` (0x00695300 at 0x007A61D5): health at or below 0 for a target of any kind. A
    /// placeable with no health left fails -7 (0x007A646F) before the draw is asked for (0x007A61EA); one with health is
    /// prepared for, its draw waited for.
    #[test]
    fn attack_prepare_0x007a6150_fails_a_placeable_with_no_health_before_drawing() {
        for (health, goes_on) in [(0, false), (3, true)] {
            let mut world = World::default();
            let (attacker, creature, order) = in_reach(&mut world, 1);
            let area = world.get(creature).unwrap().area;
            let placeable = world.add(ObjectType::Placeable, "p", "p", area, HERE + Vec3::X);
            world.get_mut(placeable).unwrap().state.insert("health", health);
            approached(
                &mut world,
                attacker,
                AttackOrder {
                    target: placeable,
                    ..order
                },
            );
            let mut host = reach_host(Some(1.0));
            let mut f = Functions::new(&mut world);
            let answer = step(&mut f, &mut host, attacker, 0.0);
            let drew = host.lines.iter().any(|l| l.contains("draws before its swing"));
            assert_eq!(drew, goes_on, "{health}: {:?}", host.lines);
            if goes_on {
                assert_eq!(answer, Answer::GoingOn, "the draw is waited for");
            } else {
                let destroyed = crate::game::combat::attack::TARGET_DESTROYED;
                assert_eq!(answer, Answer::Failed(destroyed), "{health}");
            }
            assert!(host.played.is_empty());
        }
    }

    /// The standing draw is asked for first (`SetWeaponState(1, overlay 0)` at 0x007A61EA) and the side turn attack queued
    /// behind it waits for it: nothing plays until the draw's clip is over.
    #[test]
    fn attack_prepare_0x007a6150_the_side_attack_waits_for_the_draw() {
        let mut world = World::default();
        let (attacker, _, _) = in_reach(&mut world, 47);
        let mut host = reach_host(Some(1.0));
        let mut f = Functions::new(&mut world);
        f.data = Some(&OGRE);
        assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::GoingOn);
        assert!(host.played.is_empty());
        assert_eq!(step(&mut f, &mut host, attacker, 0.5), Answer::GoingOn);
        assert!(host.played.is_empty());
        assert_eq!(step(&mut f, &mut host, attacker, 1.0), Answer::Done, "the draw over");
        assert!(host.played.is_empty());
        assert_eq!(
            step(&mut f, &mut host, attacker, 1.0),
            Answer::GoingOn,
            "{:?}",
            host.lines
        );
        assert!(side_turned(&host));
        assert_eq!(steps(f.world, attacker), [13]);
    }

    /// A ranged attack (int 1 == 1, 0x007A61FE) turns to face and shoots (39, 2): never the side turn attack, even for an
    /// appearance with `HasTurnAttacks` and a target 90 degrees off.
    #[test]
    fn attack_prepare_0x007a6150_a_ranged_attack_never_strikes_to_the_side() {
        let mut world = World::default();
        let (attacker, _, order) = in_reach(&mut world, 47);
        approached(
            &mut world,
            attacker,
            AttackOrder {
                ranged: Some(20.0),
                ..order
            },
        );
        let mut host = reach_host(None);
        let mut f = Functions::new(&mut world);
        f.data = Some(&OGRE);
        assert_eq!(
            step(&mut f, &mut host, attacker, 0.0),
            Answer::GoingOn,
            "the turn goes on"
        );
        assert!(host.asked.contains(&"turn_toward"));
        assert!(!side_turned(&host));
        assert_eq!(steps(f.world, attacker), [39, 2]);
    }

    /// A melee attacker with `HasTurnAttacks` and its target 90 degrees off queues the side turn attack alone (13,
    /// 0x007A644C): it plays the side clip (the target on its right, 179) with no turn to face and no swing clip.
    #[test]
    fn attack_prepare_0x007a6150_strikes_a_side_target_with_the_turn_attack_alone() {
        let mut world = World::default();
        let (attacker, _, _) = in_reach(&mut world, 47);
        let mut host = reach_host(None);
        let mut f = Functions::new(&mut world);
        f.data = Some(&OGRE);
        assert_eq!(
            step(&mut f, &mut host, attacker, 0.0),
            Answer::GoingOn,
            "{:?}",
            host.lines
        );
        assert!(!host.asked.contains(&"turn_toward"));
        assert_eq!(
            host.played,
            [crate::game::combat::attack::turn_toward::PENDING_TURN_RIGHT]
        );
    }

    /// Without `HasTurnAttacks`, or with the target ahead (under 45 degrees off), the attacker turns to face (39) before its
    /// swing (1, 0x007A63E9): the turn is asked and no side clip plays.
    #[test]
    fn attack_prepare_0x007a6150_otherwise_turns_to_face_then_swings() {
        for (appearance, at) in [(1, HERE + Vec3::X), (47, HERE + Vec3::Y)] {
            let mut world = World::default();
            let (attacker, target, _) = in_reach(&mut world, appearance);
            world.get_mut(target).unwrap().position = at;
            let mut host = reach_host(None);
            // The host's body faces as the world's does, +y.
            host.orientation = Some(Vec3::Y);
            let mut f = Functions::new(&mut world);
            f.data = Some(&OGRE);
            // The preparation and the turn, then the swing within a degree.
            for now in [0.0, 0.1, 0.2] {
                step(&mut f, &mut host, attacker, now);
            }
            assert_eq!(steps(f.world, attacker), [1], "{appearance}: {:?}", host.lines);
            assert!(!side_turned(&host), "{appearance}");
            assert!(host.played.contains(&ATTACK_SWING), "{appearance}");
            if appearance == 1 {
                assert!(host.asked.contains(&"turn_toward"), "a side target is turned to");
            }
        }
    }

    /// The choice is `AttackPrepare`'s own run's (the angle at 0x007A630F, the sub-actions queued then): a target that moves
    /// while the draw plays changes neither the side attack chosen nor the turn and swing chosen.
    #[test]
    fn attack_prepare_0x007a6150_chooses_once_before_the_draw() {
        for (start, moved, side) in [
            (HERE + Vec3::X, HERE + Vec3::Y, true),
            (HERE + Vec3::Y, HERE + Vec3::X, false),
        ] {
            let mut world = World::default();
            let (attacker, target, _) = in_reach(&mut world, 47);
            world.get_mut(target).unwrap().position = start;
            let mut host = reach_host(Some(1.0));
            host.orientation = Some(Vec3::Y);
            {
                let mut f = Functions::new(&mut world);
                f.data = Some(&OGRE);
                assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::GoingOn, "the draw");
            }
            world.get_mut(target).unwrap().position = moved;
            let mut f = Functions::new(&mut world);
            f.data = Some(&OGRE);
            step(&mut f, &mut host, attacker, 1.0);
            step(&mut f, &mut host, attacker, 1.0);
            assert_eq!(side_turned(&host), side, "{start:?} then {moved:?}: {:?}", host.lines);
        }
    }

    /// Table 104 with one row for a main hand's hit, its animation `row`: the row every forced hit picks. Its second row,
    /// an off hand's miss, makes the key's hands field two bits wide, as the game's table is (`ComputeColumnWidths`
    /// 0x00A3AE10): a key of both hands is past a field one bit wide and finds nothing.
    fn one_hit_row(row: i32) -> crate::test_support::TableRows {
        use crate::game::swing::{NO_LIST_ANSWER, SWING_TABLE};
        /// The table's row id of the one row, and its hands and result: the main hand's hit.
        const ID: i32 = 1;
        const MAIN_HAND: i32 = 1;
        const HIT: i32 = 1;
        /// The second row's id, hands and result: the off hand's miss.
        const OFF_ID: i32 = 2;
        const OFF_HAND: i32 = 2;
        const MISS: i32 = 3;
        crate::test_support::TableRows::default()
            .int(SWING_TABLE, "WeaponWield", ID, MAIN_HAND)
            .int(SWING_TABLE, "AttackerResult", ID, HIT)
            .int(SWING_TABLE, "AttackerAnimation", ID, row)
            .int(SWING_TABLE, "WeaponWield", OFF_ID, OFF_HAND)
            .int(SWING_TABLE, "AttackerResult", OFF_ID, MISS)
            .ids(SWING_TABLE, &[NO_LIST_ANSWER, ID, OFF_ID])
    }

    /// Drives an attack in reach, forcing a hit, through its draw and its turn to the swing, with `host`'s clips and the
    /// swings' table `data`; answers the swing's end.
    fn swing_played(host: &mut Recorded, data: &dyn crate::world::game::Data) -> f32 {
        let mut world = World::default();
        let (attacker, _, order) = attacking(&mut world, 1);
        approached(&mut world, attacker, order);
        host.stance = Some(1.0);
        host.grid = Some(open_ground());
        let mut f = Functions::new(&mut world);
        f.data = Some(data);
        for now in [0.0, 1.0, 1.0, 1.0] {
            step(&mut f, host, attacker, now);
        }
        blow(f.world, attacker).until
    }

    /// `PlayAttackAnimationRow` (0x006A41A0): a picked row the creature has no node for (`HasAnimation` false, 0x006A41B4)
    /// plays Attack v1 (row 0x6B) instead, timed by Attack v1's clip.
    #[test]
    fn a_swing_row_the_creature_lacks_plays_attack_v1_timed_by_its_clip() {
        let mut host = host();
        host.clips.insert(ATTACK_SWING, 2.0);
        let until = swing_played(&mut host, &one_hit_row(ATTACK_SWING + 1));
        assert_eq!(host.played, [ATTACK_SWING]);
        // Attack v1's 2000 ms less its fade of 400 ms, from the swing's start at 1.0 s.
        assert!((until - (1.0 + 1.6)).abs() < 1e-6, "{until}");
    }

    /// A picked row the creature has is played as given and timed by its own clip, not Attack v1's.
    #[test]
    fn a_swing_row_the_creature_has_plays_itself_timed_by_its_own_clip() {
        let row = ATTACK_SWING + 1;
        let mut host = host();
        host.clips.insert(ATTACK_SWING, 2.0);
        host.clips.insert(row, 1.0);
        let until = swing_played(&mut host, &one_hit_row(row));
        assert_eq!(host.played, [row]);
        // 1000 ms less its fade of 200 ms.
        assert!((until - (1.0 + 0.8)).abs() < 1e-6, "{until}");
    }

    /// A swing under way (`CSSubActionHandler::Swing` 0x007A87C0, its later runs): the command strikes nothing itself,
    /// whatever its attacker's record says, and is done when the swing's time is out, not before: its list empty, the
    /// command finished for its owner's next step to end with success.
    #[test]
    fn a_swing_under_way_strikes_nothing_itself_and_is_done_when_its_time_is_out() {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        let swing = swinging(target, crate::game::combat::attack::RESULT_MISS);
        world.get_mut(attacker).unwrap().creature.attack.hands = swing.swing.hands;
        at_blow(&mut world, attacker, order, StrikeKind::Swing, Some(swing));
        let mut host = Recorded { now: 1.0, ..host() };
        let mut f = Functions::new(&mut world);
        assert_eq!(step(&mut f, &mut host, attacker, 1.1), Answer::GoingOn);
        assert!(host.lines.is_empty(), "no blow is struck by the command's step");
        assert_eq!(f.world.clip_events.waiting(), 0);
        assert_eq!(step(&mut f, &mut host, attacker, 2.0), Answer::Done);
        assert_eq!(current_kind(f.world, attacker), Some(ATTACK));
        assert!(f.world.finished(attacker));
    }

    /// `CSSubActionHandler::Swing` (0x007A87C0) tests its attacker before the wait on every run (0x007A8830 before 0x007A8867):
    /// an attacker disabled mid-clip (its effects' bit 4) ends the swing -8, its blow not yet struck never landing.
    #[test]
    fn swing_0x007a87c0_an_attacker_disabled_mid_clip_ends_minus_eight() {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        at_blow(
            &mut world,
            attacker,
            order,
            StrikeKind::Swing,
            Some(swinging(target, 1)),
        );
        world
            .get_mut(attacker)
            .unwrap()
            .effects
            .push(crate::game::effects::EffectData {
                flags: crate::game::combat::attack::swing::FLAG_SWING_DISABLED,
                ..Default::default()
            });
        let mut host = host();
        let mut f = Functions::new(&mut world);
        let disabled = crate::game::combat::ability::DISABLED;
        assert_eq!(step(&mut f, &mut host, attacker, 0.6), Answer::Failed(disabled));
        assert!(
            host.lines.last().unwrap().ends_with(&format!(": {disabled}")),
            "{:?}",
            host.lines
        );
        assert_eq!(current_kind(f.world, attacker), None, "the command is over");
    }

    /// A later run of the swing (its flag 0 set, 0x007A8867 `JNZ 0x007a8bb0`) only waits its time out (`RemainingMs`
    /// 0x007A1AE0): the target is not asked again, so a target that dies mid-clip leaves the swing to go on, and it is
    /// done once its time is over.
    #[test]
    fn swing_0x007a87c0_a_later_run_waits_without_testing_the_target() {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        at_blow(
            &mut world,
            attacker,
            order,
            StrikeKind::Swing,
            Some(swinging(target, 1)),
        );
        world.set_dead_for_test(target, true);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        assert_eq!(step(&mut f, &mut host, attacker, 0.6), Answer::GoingOn);
        assert_eq!(
            step(&mut f, &mut host, attacker, 1.5),
            Answer::GoingOn,
            "still within its time"
        );
        assert_eq!(step(&mut f, &mut host, attacker, 2.0), Answer::Done);
        assert_eq!(current_kind(f.world, attacker), Some(ATTACK));
    }

    /// A swing whose key merges to a result of 0 (0x007A8991 `JZ 0x007a8a7f`) plays no clip: its time stays 0 and flag 0
    /// clear, so the run answers 1 at once (0x007A8BB0, `RemainingMs` 0), with no lunge.
    #[test]
    fn swing_0x007a87c0_a_result_of_zero_plays_nothing_and_ends_at_once() {
        let mut world = World::default();
        let (attacker, target, _) = attacking(&mut world, 0);
        let mut host = Recorded { now: 1.0, ..host() };
        let mut f = Functions::new(&mut world);
        let set_up = melee_swing(&mut f, &mut host, attacker, target, Swing::default());
        assert!(matches!(set_up, Ok(None)), "{set_up:?}");
        assert!(host.played.is_empty(), "{:?}", host.played);
        assert!(host.lunges.is_empty());
        assert!(!f.world.get(attacker).unwrap().creature.lunging);
    }

    /// A shot under way at `target`, its main hand's record `result`: its arrow (row 7, key 9) loaded at 1 s and launched
    /// at 2 s, its blow at 3 s, its step over at 2.5 s.
    fn shooting(target: u32, result: i32) -> SwingState {
        let mut shot = swinging(target, result);
        shot.is_swing = false;
        shot.melee = false;
        shot.impacts = vec![Impact {
            at: 3.0,
            hand: None,
            main_hand: true,
            done: false,
        }];
        shot.until = 2.5;
        shot.shot = Some(Shot {
            row: 7,
            launch_at: 2.0,
            key: 9,
            seconds: 1.0,
            launched: false,
            flight: None,
            arrow: None,
            last: 0.0,
            arrived: false,
            stuck: None,
            miss: None,
            load_at: Some(1.0),
            held: false,
            offset: 0.0,
            crust: 0,
            hook: None,
        });
        shot
    }

    /// The attacker's list at a shot under way ([`shooting`]).
    fn at_shot(world: &mut World, attacker: u32, order: AttackOrder, shot: SwingState) {
        let order = AttackOrder {
            ranged: Some(20.0),
            ..order
        };
        at_blow(world, attacker, order, StrikeKind::Shot, Some(shot));
    }

    /// A shot's arrow is made at its load event and shown held each frame until it leaves (0x006B6F60, 0x007E6F70); at
    /// its launch it becomes its own object, the planned blow going with it, and the step is done at its own time with
    /// the arrow still away (0x007A4DD0's steps; DAOLib dev/COMBAT.md, "An arrow's flight").
    #[test]
    fn a_shots_arrow_is_held_from_its_load_and_is_its_own_from_its_launch() {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        at_shot(&mut world, attacker, order, shooting(target, 1));
        let mut host = host();
        let mut f = Functions::new(&mut world);
        assert_eq!(step(&mut f, &mut host, attacker, 0.5), Answer::GoingOn);
        assert!(host.held.is_empty(), "not made before its load");
        step(&mut f, &mut host, attacker, 1.2);
        step(&mut f, &mut host, attacker, 1.4);
        assert_eq!(host.held, [9, 9], "shown held each frame");
        assert!(blow(f.world, attacker).shot.as_ref().unwrap().held);
        // No main hand item and no ammunition: the offset +0x4F0 is the 0.0 the load starts with (0x006B6F99), so the arrow
        // hangs at the hold node's origin, and a crust +0x4AC of 0 places nothing (the JZ at 0x007E706C).
        assert_eq!(host.held_at, [(Vec3::ZERO, 0); 2]);
        assert_eq!(step(&mut f, &mut host, attacker, 2.1), Answer::GoingOn, "Fire plays on");
        assert!(blow(f.world, attacker).shot.is_none());
        assert!(blow(f.world, attacker).impacts.is_empty(), "the blow is the arrow's");
        assert_eq!(host.away.len(), 1);
        let away = &host.away[0];
        assert!(away.shot.launched && away.shot.arrow.is_some());
        assert_eq!((away.target, away.impact.at), (target, 3.0));
        // Heard from above the shooter's feet to above the target's.
        let above = Vec3::Z * PROJECTILE_HEIGHT;
        assert_eq!(host.launched, [(HERE + above, HERE + Vec3::X + above)]);
        assert_eq!(step(&mut f, &mut host, attacker, 2.5), Answer::Done);
        assert_eq!(host.away.len(), 1, "the arrow flies on after the command");
    }

    /// `CProjectile::AttachToHoldNode` (0x007E6F70) with what the load wrote (`OnAnimEventProjectileLoad` 0x006B6F60): the
    /// arrow hangs on the hold node at the unit z scaled by its offset +0x4F0 (0x007E7006..0x007E701B), the main hand's
    /// bitm_base `ProjectileOffset` (column 0xFA66B18D, the store at 0x006B70DD), and its crust +0x4AC, the ammunition's
    /// `ITEM_CRUST` (0x006B7101), is the effect placed on it (0x007E7062). Both are read once, at the load.
    #[test]
    fn a_held_arrow_hangs_at_its_weapons_offset_with_its_ammunitions_crust() {
        /// Fixture: the bow's base item and its ProjectileOffset.
        const BOW: i32 = 19;
        const OFFSET: f32 = 0.25;
        /// Fixture: the arrows' base item and their crust effect.
        const ARROWS: i32 = 27;
        const CRUST: i32 = 12;
        const BOWS: crate::test_support::Tables = crate::test_support::Tables {
            floats: &[(crate::game::items::BITM_BASE, "ProjectileOffset", BOW, OFFSET)],
            ..crate::test_support::Tables::NONE
        };
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        let mut item = |base: i32, slot: i32| {
            let id = world.add(
                ObjectType::Item,
                "i",
                "i",
                crate::scripting::value::OBJECT_INVALID,
                Vec3::ZERO,
            );
            world.get_mut(id).unwrap().item =
                Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                    base_item: base,
                    stack: 1,
                    ..Default::default()
                }));
            world.get_mut(attacker).unwrap().equipped.insert(slot, id);
            id
        };
        item(BOW, crate::game::items::SLOT_MAIN);
        let arrows = item(ARROWS, crate::game::items::SLOT_RANGEDAMMO);
        world
            .get_mut(arrows)
            .unwrap()
            .locals
            .ints
            .insert("ITEM_CRUST".into(), CRUST);
        at_shot(&mut world, attacker, order, shooting(target, 1));
        let data = BOWS;
        let mut host = Recorded { now: 1.1, ..host() };
        {
            let mut f = Functions::new(&mut world);
            f.data = Some(&data);
            assert_eq!(
                step(&mut f, &mut host, attacker, 1.2),
                Answer::GoingOn,
                "the aim goes on"
            );
        }
        assert_eq!(host.held_at, [(Vec3::new(0.0, 0.0, OFFSET), CRUST)]);
        // The projectile keeps the crust its load stored at +0x4AC (0x006B7101), whatever the ammunition's local becomes.
        world
            .get_mut(arrows)
            .unwrap()
            .locals
            .ints
            .insert("ITEM_CRUST".into(), 0);
        let mut f = Functions::new(&mut world);
        f.data = Some(&data);
        assert_eq!(step(&mut f, &mut host, attacker, 1.4), Answer::GoingOn);
        assert_eq!(host.held_at, [(Vec3::new(0.0, 0.0, OFFSET), CRUST); 2]);
    }

    /// The attacker's two hands' records as the scripts left them: a hit (1) for the main hand, a critical (2) for the off.
    fn records(target: u32) -> [crate::game::combat::attack::combat_data::Hand; 2] {
        [
            crate::game::combat::attack::combat_data::Hand {
                result: 1,
                target,
                effect: 4,
            },
            crate::game::combat::attack::combat_data::Hand {
                result: 2,
                target,
                effect: 5,
            },
        ]
    }

    /// `OnAnimEventProjectileLoad` (0x006B6F60) for an attack: the main hand's record is copied into the projectile
    /// (0x006B7212..0x006B7237) and the caster's reset to {0, -1, -1} (0x006B723A..0x006B724E); the off hand's is left.
    #[test]
    fn a_shots_load_hands_the_main_hands_record_to_the_arrow_and_resets_the_shooters() {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        world.get_mut(attacker).unwrap().creature.attack.hands = records(target);
        at_shot(&mut world, attacker, order, shooting(target, 1));
        let mut host = host();
        let mut f = Functions::new(&mut world);
        step(&mut f, &mut host, attacker, 0.5);
        assert_eq!(
            f.world.get(attacker).unwrap().creature.attack.hands,
            records(target),
            "nothing before the load"
        );
        step(&mut f, &mut host, attacker, 1.2);
        let hands = f.world.get(attacker).unwrap().creature.attack.hands;
        assert_eq!(hands[0], crate::game::combat::attack::combat_data::Hand::RESET);
        assert_eq!(
            (hands[0].result, hands[0].target, hands[0].effect),
            (0, crate::scripting::value::OBJECT_INVALID, -1)
        );
        assert_eq!(hands[1], records(target)[1], "the off hand's record is not touched");
        // The projectile keeps the record as it was.
        let s = blow(f.world, attacker);
        assert_eq!((s.swing.hands[0].result, s.swing.hands[0].target), (1, target));
    }

    /// The load pushes the made projectile on the back of the creature's queue and sets the look-at's loaded parts
    /// (0x006B72B5..0x006B72EE), once for the shot, however many frames it is held.
    #[test]
    fn a_shots_load_queues_its_arrow_and_sets_the_look_at_once() {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        world.get_mut(attacker).unwrap().creature.loaded.queue.push(3);
        at_shot(&mut world, attacker, order, shooting(target, 1));
        let mut host = Recorded { now: 1.1, ..host() };
        let mut f = Functions::new(&mut world);
        step(&mut f, &mut host, attacker, 1.2);
        step(&mut f, &mut host, attacker, 1.4);
        let loaded = &f.world.get(attacker).unwrap().creature.loaded;
        assert_eq!(loaded.queue, [3, 9], "pushed on the back, once");
        assert_eq!(loaded.look_parts, crate::game::end_shared::LOADED_LOOK_PARTS);
        assert!(loaded.look_loaded);
    }

    /// An attack whose weapon gives no projectile (row 0, 0x006B709F) makes none: the shooter's record is not reset,
    /// nothing is queued and the look-at is left.
    #[test]
    fn a_shot_with_no_projectile_loads_nothing_and_keeps_the_record() {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        world.get_mut(attacker).unwrap().creature.attack.hands = records(target);
        let mut shot = shooting(target, 1);
        shot.shot = None;
        at_shot(&mut world, attacker, order, shot);
        let mut host = Recorded { now: 1.1, ..host() };
        let mut f = Functions::new(&mut world);
        assert_eq!(
            step(&mut f, &mut host, attacker, 1.2),
            Answer::GoingOn,
            "the shot goes on"
        );
        let o = f.world.get(attacker).unwrap();
        assert_eq!(o.creature.attack.hands, records(target));
        assert!(o.creature.loaded.queue.is_empty());
        assert!(!o.creature.loaded.look_loaded);
        assert!(host.held.is_empty());
    }

    /// With the attack no longer the current command, its list is let go and the load event makes nothing (0x006B6F7B):
    /// no arrow held, none queued, the look-at not loaded.
    #[test]
    fn a_shot_whose_command_is_gone_loads_nothing() {
        let mut world = World::default();
        let (attacker, target, order) = attacking(&mut world, 0);
        at_shot(&mut world, attacker, order, shooting(target, 1));
        world.clear_all_commands(attacker);
        let mut host = Recorded { now: 1.1, ..host() };
        let mut f = Functions::new(&mut world);
        step(&mut f, &mut host, attacker, 1.2);
        let loaded = &f.world.get(attacker).unwrap().creature.loaded;
        assert!(loaded.queue.is_empty() && !loaded.look_loaded);
        assert!(host.held.is_empty());
    }

    /// The shot's step (0x007A6490, then 0x007A4DD0) queues nothing for a target the level's ray does not see: the step
    /// is done with no shot made, and the command, its list empty, is finished for its next step to end with success.
    #[test]
    fn a_target_not_seen_is_not_shot_at_and_the_command_ends_in_success() {
        let mut world = World::default();
        let (attacker, _, order) = attacking(&mut world, 1);
        let order = AttackOrder {
            ranged: Some(20.0),
            ..order
        };
        at_blow(&mut world, attacker, order, StrikeKind::Shot, None);
        let mut host = Recorded {
            blind: true,
            orientation: Some(Vec3::X),
            ..host()
        };
        let mut f = Functions::new(&mut world);
        assert_eq!(step(&mut f, &mut host, attacker, 0.0), Answer::Done);
        assert!(host.played.is_empty() && host.away.is_empty());
        assert!(f.world.finished(attacker));
    }
}
