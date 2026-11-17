//! One attack command carried out (DAOLib dev/COMBAT.md, "The attack command"; dev/TURN_BASED.md, "How close a melee
//! attack strikes from"). One command is one swing: the attacker walks into reach of its target, turns to face it, the
//! scripts resolve the blow in COMMAND_PENDING ([`crate::game::combat::attack::swing::attack_pending`]), the swing plays, its impact sends the attacker
//! ATTACK_IMPACT per hand ([`crate::game::combat::attack::swing::attack_impact`]), and the command ends with COMMAND_SUCCESSFUL, after which the AI
//! queues the next. A ranged weapon's attacker (Type 5 or 6, a bow or a staff) approaches into its band and shoots
//! (sub-action 15); a melee one walks to its place on the target's melee ring (the places' layout: DAOLib
//! dev/TURN_BASED.md:201-247). The weapons are drawn as part of the attack (on the move, else standing before the turn),
//! the turn is the movement controller's, the swing's clip is table 104's pick by the merged result (0x0069F530) and its
//! lunge closes on the ring place; a large creature with turn attacks strikes to the side. A shot's arrow flies as its own
//! object once loosed ([`super::fly_arrows`]).
//!
//! The rule is [`AttackState`]'s; what it asks of the attacker's body (its clips, its walk, its turn, its root motion) and
//! of the scene (the level's rays, the walk grid, the arrows shown and heard) it asks of its [`AttackHost`], which the
//! app answers with Bevy's players and the install. What a use's carrier asks too is [`CarrierHost`]'s.

use super::{
    AIM, AIM_LOOP, ARROW_LAUNCH_HEIGHT, ATTACK_SWING, ArrowAway, AttackState, FIRE, Impact, NO_SPACE, SWING_SECONDS,
    Shot, ShotClips, ShotEvents, ShotPlan, SwingEvents, SwingState, WITHDRAW, aim_wait_failure, arrow_aim_of,
    plan_shot, reactions, strike, swing_impacts,
};
use crate::game::approach::Ranged;
use crate::game::carrier::{Blend, CarrierHost, turn_to_face};
use crate::game::cast::PROJECTILE_HEIGHT;
use crate::game::combat::attack::combat_data::Swing;
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::USE_ABILITY;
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
    /// The command's end as the shared end leaves the body (`Commands::EndShared` 0x00746A0C: `RequestStop` 0x00A63AC0
    /// unless the keys drive it): the pause playing where it already stands, else the controller's stop.
    fn stand_at_end(&mut self);
    /// `AttackEnd`'s pause (0x00746B50): stopped where it is, row 1 played through the creature's slot 44 at speed 1.0
    /// with the blend code -2.0 (0x00AFF63C), a fade over a fifth of the clip.
    fn pause_at_end(&mut self);
    /// The row's clip played once at `speed`, faded in over `fade` seconds (none: the usual blend); the creature has it.
    fn play_at(&mut self, row: i32, speed: f32, fade: Option<f32>);
    /// The pause played, looping, at the usual blend: what a creature with no clip for a step's row shows.
    fn play_pause(&mut self);
    /// The events of the row's clip as a swing uses them, where they could be read.
    fn swing_events(&self, row: i32) -> Option<SwingEvents>;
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
    /// A hand's miss reached its AttackImpactReaction: `target` may evade (`PlayMissEvadeReaction` 0x006AAE20).
    fn evade(&mut self, target: u32);
    /// The shot's arrow, made, shows held at the shooter's hand this frame: a child of its Prop01 at `at` in that node's
    /// frame, its crust effect `crust` (0 for none) placed on it (`CProjectile::AttachToHoldNode` 0x007E6F70).
    fn arrow_held(&mut self, shooter: u32, key: u32, row: i32, at: Vec3, crust: i32);
    /// The arrow let go, for its sound: from where to where it is heard to fly, and for how long.
    fn arrow_launched(&mut self, shooter: u32, target: u32, row: i32, from: Vec3, to: Vec3, seconds: f32);
    /// The arrow is its own object from here ([`super::fly_arrows`] flies it), whatever becomes of the command.
    fn arrow_away(&mut self, arrow: ArrowAway);
}

impl AttackState {
    /// The attack ends with a status: the command completed (if it is still the one under way), the creature stopped
    /// and standing.
    ///
    /// The attack's end (`AttackEnd` 0x00746B30, DAOLib dev/COMBAT.md): where the command's status (the handler's +0x50,
    /// as `SendCommandComplete` 0x00743DD0 sends it; `EndShared` hands it over at 0x007469F4) is not 1 and the creature
    /// has a ranged weapon (`HasRangedWeapon` 0x006A2AD0, asked at 0x00746B50: humanoid, main hand Type 5 or 6) it plays
    /// the pause before the shared end ([`crate::game::combat::attack::swing::attack_end`], [`AttackHost::pause_at_end`]). It plays nothing for a
    /// melee attacker or after a success: the creature's pose then is its movement animation controller's (state 0,
    /// `MovementController::SetState` 0x00A63800), which [`AttackHost::stand_at_end`] leaves it to. The root motion's
    /// flags (a lunge's) are cleared by the shared end.
    fn end(self, f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32, status: i32) {
        f.world.melee.release(object, None);
        let current = f.world.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current == Some(self.command) {
            f.world.complete(object, status);
        }
        Self::attack_end(f, host, object, status);
        let now = host.now();
        host.say(format!("{now:.2} s: object {object} ends its attack: {status}"));
    }

    /// `Commands::AttackEnd` (0x00746B30) as the attacker's body has it, at every end of the command, a clear's too
    /// (`CSCommandHandler::End` 0x00742190 stores the clear's -2 at the handler's +0x50 before the end handler runs): the
    /// pause for a ranged weapon's attacker whose status is not 1, the weapon asked now (0x00746B50), else the shared
    /// end's stand.
    fn attack_end(f: &Functions<'_>, host: &mut dyn AttackHost, object: u32, status: i32) {
        if crate::game::combat::attack::swing::attack_end(
            status,
            crate::game::combat::attack::reach::has_ranged_weapon(f, object),
        ) {
            host.pause_at_end();
        } else {
            host.stand_at_end();
        }
    }

    /// One frame of a creature's attack: its approach, its swing, or its end. The state while the attack goes on.
    pub fn carry_out(self, f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32) -> Option<Self> {
        let now = host.now();
        let target = self.target;
        // Cleared under it (ClearAllCommands, a deathblow put in front): nothing more to do.
        let current = f
            .world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .map(|c| (c.id, c.kind));
        if current.map(|c| c.0) != Some(self.command) {
            f.world.melee.release(object, None);
            // An ability put in its place plays its own clips, perhaps already this frame: standing here would put the
            // pause over its cast. So does an ExecuteEffect (its effect's pose).
            // Otherwise the clear ends the attack through `AttackEnd` (0x00746B30) with its status, `CLEARED` (not 1): a
            // ranged attacker has its pause played, as at any end that did not succeed.
            if current.is_some_and(|c| c.1 == USE_ABILITY || c.1 == crate::game::commands::EXECUTE_EFFECT) {
                host.drop_path();
            } else {
                Self::attack_end(f, host, object, crate::game::commands::CLEARED);
            }
            host.say(format!("{now:.2} s: object {object}'s attack is cleared"));
            return None;
        }
        // A shot's aim wait, each run until it is over (`CSSubActionHandler::AimWait` 0x007A2410): the cone is measured
        // from the shooter's orientation vector. An attack keeps no point to aim at beside its target.
        if self
            .swing
            .as_ref()
            .and_then(|s| s.aim_wait)
            .is_some_and(|(from, to)| now >= from && now < to)
        {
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
                self.end(f, host, object, status);
                return None;
            }
        }
        // The swing's later runs (`CSSubActionHandler::Swing` 0x007A87C0) test the attacker first, as its first did: dead
        // (-1, 0x007A8820) or its effects' bit 4 (-8, 0x007A8830), before the wait (0x007A8867), so no blow left lands.
        if self.swing.as_ref().is_some_and(|s| s.is_swing)
            && let Some(status) = crate::game::combat::attack::swing::swing_run_failure(f, object)
        {
            self.end(f, host, object, status);
            return None;
        }
        if self.swing.is_some() {
            return self.swinging(f, host, object);
        }
        self.advance(f, host, object)
    }

    /// The swing or the shot under way: its clips' steps, its reactions, its arrow's load and launch and its blows at the
    /// clip's events, then its end.
    fn swinging(mut self, f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32) -> Option<Self> {
        let now = host.now();
        let target = self.target;
        let s = self.swing.as_mut()?;
        // The clip's events are the animation's: it does not advance while the creature is out of the scene (the band
        // pass's show distance), so they wait for its return, while the command's own time goes on.
        s.wait_for_scene(crate::world::objects::scene::away(f.world, object));
        while let Some(&(at, row, repeat, blend)) = s.steps.first()
            && now >= at
        {
            s.steps.remove(0);
            host.play(row, repeat, blend);
        }
        // Each AttackImpactReaction (event 2) reaches `PlayMissEvadeReaction` (0x006AAE20) with its own hand's record
        // (`OnAttackImpactReactionEvent` 0x006AB040: "Left" in the text, the off hand's): that record a miss, its target
        // may evade (the target's side of the gate is the evade's own).
        for r in s.reacts.iter_mut().filter(|r| !r.done && now >= r.at) {
            r.done = true;
            // The record as it stands now, not as the swing began with it (`GetMainHandAttackRecord`,
            // `GetOffHandAttackRecord` at the event, 0x006AB040).
            let Some(hand) = f
                .world
                .get(object)
                .map(|o| o.creature.attack.hands[r.hand.unwrap_or(0)])
            else {
                continue;
            };
            if hand.result == crate::game::combat::attack::RESULT_MISS {
                host.evade(hand.target);
            }
        }
        // Made at the shot's ProjectileLoad and held at the hand until it leaves (0x007E6F70; HideLaunch, the alpha 0
        // while held, is off for arrows and bolts).
        if let Some(shot) = s.shot.as_mut()
            && !shot.launched
            && shot.load_at.is_some_and(|t| now >= t)
            && now < shot.launch_at
        {
            if !shot.held {
                // `OnAnimEventProjectileLoad` (0x006B6F60): the main hand's record handed to the projectile (the shot's
                // own `swing.hands`, 0x006B7212..0x006B7237) and the caster's reset to {0, -1, -1} (0x006B723A..0x006B724E),
                // so a later impact event of the shooter's finds no attack; then the made projectile queued and the
                // look-at's loaded set on.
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
                shot.hook = crate::game::combat::projectile_manager::start_hook(
                    true,
                    world.get(target).is_some(),
                    None,
                    || crate::game::combat::projectile_manager::pick_target_hook(result, || world.random.crt_rand()),
                );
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
            // (`AttachToHoldNode` 0x007E6F70's (0, 0, offset)), and its world turn, the node's ([`crate::game::combat::projectile::Flying::released_from`]).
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
        // A melee swing's blows (a shot's is its arrow's).
        for i in 0..s.impacts.len() {
            if s.shot.is_some() || s.impacts[i].done || now < s.impacts[i].at {
                continue;
            }
            s.impacts[i].done = true;
            // An impact raises the blow of its own hand; a hand with no record raises none (the demon's "|Left" clips).
            // The hand's record is read from the creature as the event falls (`OnAnimEventAttackImpact` 0x006A6230 takes
            // `GetMainHandAttackRecord` or `GetOffHandAttackRecord` then, and `RaiseAttackImpact` 0x006A6080 reads its
            // result, target and effect): what a script has set since the swing began is what is raised, at the
            // record's own target. A shot with no projectile keeps the records it was loosed with.
            let (mut blow, struck) = match s.impacts[i].hand {
                Some(h) => {
                    let live = f.world.get(object).map(|o| o.creature.attack.hands);
                    let mut blow = s.swing.clone();
                    blow.hands = live.unwrap_or_default();
                    (blow.of_hand(h), blow.hands[h].target)
                }
                None => (s.swing.clone(), target),
            };
            // The weapon of its on-hit events: the off hand's where the event's string has "|Left" (`SwingIsMainHand`
            // 0x0069E690, called at 0x006A61A1).
            blow.left = !s.impacts[i].main_hand;
            // ATTACK_IMPACT per hand (`RaiseAttackImpact` 0x006A6080) and the weapons' on-hit events.
            let results = strike(f, object, struck, &blow, false);
            host.say(format!("{now:.2} s: object {object} strikes {target}: {results:?}"));
        }
        if now >= s.until {
            self.end(f, host, object, SUCCESSFUL);
            return None;
        }
        Some(self)
    }

    /// The attack before its swing: the approach, the draw, the turn to face and the pending step.
    fn advance(mut self, f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32) -> Option<Self> {
        let now = host.now();
        let target = self.target;
        // StopClipTravelLeft (0x00A636B0), for the approach's goal tests.
        let stop_left = host.stop_left(f.world, object);
        // The target gone or dead: COMMAND_FAILED_TARGET_DESTROYED.
        let Some(there) = f
            .world
            .get(target)
            .filter(|_| !f.world.creature_dead(target))
            .map(|o| o.position)
        else {
            self.end(f, host, object, crate::game::combat::attack::TARGET_DESTROYED);
            return None;
        };
        let here = host.here();
        // The approach is the one `Commands::AttackStart` (0x00742FD0, at 0x00743057) chose at the start, whatever the hands
        // hold now ([`AttackState::ranged`]): sub-action 15 (0x007AA200) for a ranged weapon, in range when the target is
        // within its Range, else a walk toward the target; else sub-action 4 (0x007AA560), the target asked for the
        // attacker's place on its melee ring on every update, claiming it (-5 where the ring has no room); in reach is
        // InMeleeReach, the centres within both spaces and 1.2 m and the attacker within 1.25 m of the place; else it walks
        // to the place, found again as the goal moves.
        let ranged = self.ranged;
        // The approach's first run (flag 0 clear) that does not answer 1 at once draws on the move: `SetWeaponState(creature,
        // int 2 = 1, overlay 1)` (0x007A4F90; ApproachMelee at 0x007AA76E after `InMeleeReach` failed at 0x007AA74D `JZ`,
        // ApproachRanged after its band-and-sight test, before `CheckModalAbilities` and the goal), whatever the move update
        // then finds.
        let first_run = !self.approach.begun && !self.turning && self.prepared.is_none();
        let (arrived, goal, draws) = if self.turning || self.prepared.is_some() {
            // The sub-actions after the approach are separate from it: the arrival is not asked again.
            (true, there.xy(), false)
        } else if let Some(range) = ranged {
            // Within the stop distance, and with a line of sight (0x0067C750): the shot's ray, eye to eye, over the
            // level's collision. In the band without one the stop distance is cut by 1 m an update and the walk goes
            // on; once a cut would bring it to both spaces the walk is given up as an arrival:
            // the move update 0x007A9130, called by sub-action 15 (0x007AA200) with flags 7, overwrites its -6 with 1 when
            // the flags' bit 4 is set (0x007A973E, 0x007A9746 `test byte [ebp+0x14], 4`, 0x007A976E), so the approach
            // answers 1 and the attack goes on to its turn and its shot step, which tests the sight again (below).
            // A creature target: the eye-to-eye ray (mask 0x24, creatures not blocking); a placeable: the placeable
            // branch's ray (mask 4), from the attacker's eye to its place.
            let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, target);
            let sight = host.shot_sight(ray, target);
            // Both spaces as the start took them ([`AttackState::spaces`]): the approach keeps the start's.
            let spaces = self.spaces;
            // Floats 0 and 1 are the range and both spaces (float 2 = their difference); the band is about the goal, the
            // target's place with `spaces` toward the walker (0x007A6CA0), so a straight approach stops `range` from the
            // target.
            let run = Ranged {
                here: here.xy(),
                target: there.xy(),
                most: range,
                least: spaces,
                sight,
                spaces,
                stop_left,
            };
            let arrived = self
                .approach
                .ranged_over(run, || host.ranged_goal(f, object, here.xy(), there, range, spaces));
            // The first run's immediate answer 1 (0x007AA47B) leaves no band chosen.
            let draws = first_run && self.approach.band.is_some();
            (arrived, self.approach.band_goal().unwrap_or(there.xy()), draws)
        } else {
            // The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot` 0x006A8EE0 over the walk
            // grid, its own stamp lifted): none where the ring has no room.
            let Some(place) = crate::game::combat::melee_ring::melee_place(f, host.grid(), object, target, self.spaces)
            else {
                self.end(f, host, object, NO_SPACE);
                return None;
            };
            // A later run of `ApproachMelee` (flag 0 set: `GetFlag(0)`, 0x007AA684 `JNZ 0x007aa86d`) fails -8 for a creature
            // whose effects forbid its movement (0x007AA870 `CALL GetEffectsFlags`, 0x007AA875 `TEST AL, 0x1`, 0x007AA877 `JZ`,
            // 0x007AA879 `MOV EAX, 0xfffffff8`), after the ring's place is asked (0x007AA64E); `ApproachRanged` has no such test.
            if self.approach.begun && crate::game::combat::attack::swing::movement_disabled(f, object) {
                self.end(f, host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED);
                return None;
            }
            // Slot 33 (InMeleeReach) is asked at the first run, and on later runs only of a target that is no creature
            // (0x007AA893); a creature's approach ends by the band of its place alone ([`crate::game::combat::melee_ring::on_place`], the move
            // update's WithinBand of the place, 0x007A9130). InMeleeReach is only the early way out (0x007AA749 on the
            // first run, 0x007AA8CF before each re-path): a wolf's place (0.6 of its `MeleeRingOffset` 0.4 in the stand radius)
            // lies outside InMeleeReach by design, and the swing's InStrikingReach, a metre wider, lets the blow land from
            // there (DAOLib dev/TURN_BASED.md).
            let in_reach = crate::game::approach::reach_asked(f.world, self.approach.begun, target)
                && crate::game::combat::melee_ring::in_melee_reach(f, object, target, place);
            let arrived = in_reach || crate::game::combat::melee_ring::on_place(here.xy(), place);
            (arrived, place, first_run && !in_reach)
        };
        if draws {
            // `SetWeaponState(creature, 1, overlay 1)` (0x007A4F90): weapons not drawn are drawn over the legs (row 108 at
            // a 3.0 blend), or with no such clip the combat trees taken at once; drawn, its guards.
            host.overlay_stance(f.world, object, true);
        }
        if !arrived {
            // The approach's walk: a melee approach runs on a long path (flag 1 set), a ranged one only in combat
            // (`Commands::AttackStep` 0x00742FD0). A melee attack's approach is `ApproachMelee` (sub-action 4), its
            // look-ahead only toward a creature.
            let melee = ranged.is_none();
            let look_ahead = melee
                && f.world
                    .get(target)
                    .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
            if let Some(status) = host.walk(f.world, &mut self.approach, object, goal, look_ahead, stop_left, melee) {
                self.end(f, host, object, status);
                return None;
            }
            return Some(self);
        }
        // In reach: stop (`StopMovement`, so the controller leaves state 1 and the turn below can begin from idle), turn to
        // face the target, and let the scripts resolve the blow.
        host.stop_movement();
        // `CSSubActionHandler::AttackPrepare` (the attack's `CommandStep`, 0x007A6150), once: the target gone fails -7
        // (tested above), as one with no health left does (below), then `SetWeaponState(attacker, 1, overlay 0)` (0x007A4F90): weapons not drawn get the standing
        // draw (sub-action 48 put in front, `DrawOrSheathe` 0x007A26E0, done at once where the overlay's draw is under way),
        // which the turn and the swing wait for.
        if self.prepared.is_none() {
            // 0x007A61D5 `CALL ForScript_IsDead` (0x00695300), 0x007A61DC `JNZ 0x007a646f` (-7): a target of any kind with no
            // health left, a placeable as a creature, before the draw is asked for.
            if f.world.is_dead(target) {
                self.end(f, host, object, crate::game::combat::attack::TARGET_DESTROYED);
                return None;
            }
            let step = host.full_stance(f.world, object, true);
            if let Some(seconds) = step {
                host.say(format!(
                    "{now:.2} s: object {object} draws before its swing ({seconds:.2} s)"
                ));
            }
            self.prepared = Some(step.map_or(now, |seconds| now + seconds));
            // The side turn attack (`AttackPrepare` at 0x007A62C4, after the draw is asked for and the ranged choice, int 1, at
            // 0x007A61FE): a melee attacker with `HasTurnAttacks` and its target 45 to 135 degrees off its facing now attacks
            // with sub-action 13 alone, once the draw is over: no turn to face, no swing.
            self.side_attack =
                ranged.is_none() && crate::game::combat::attack::swing::turn_attack_wanted(f, object, target);
        }
        if self.prepared.is_some_and(|until| now < until) {
            return Some(self);
        }
        if self.side_attack {
            return self.pending_turn(f, host, object);
        }
        // The turn's goal (TurnToObject, sub-action 39, 0x007A69E0, [`crate::game::combat::attack::turn_toward::turn_goal`]): the target's position for a
        // ranged weapon, else its strike point as seen from the attacker. `AttackPrepare` adds it before the shot's step as
        // before the swing.
        let Some(goal) = crate::game::combat::attack::turn_toward::turn_goal(f, object, target) else {
            self.end(f, host, object, crate::game::combat::attack::FAILED);
            return None;
        };
        // The turn (sub-action 39, `CSSubActionHandler::TurnToward` 0x007A51F0, [`turn_to_face`]), the same turn a use's
        // is: each run gives the movement controller the way to the target where it now is, so the turn follows a moving
        // target, and the command waits while the angle is over a degree. The way is made unit first (0x007A6AB5).
        let way = crate::game::combat::attack::turn_toward::turn_to_object_way(goal, here);
        match turn_to_face(f, host, object, way, &mut self.turning) {
            TurnRun::Disabled => {
                self.end(f, host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED);
                return None;
            }
            TurnRun::Turning => return Some(self),
            TurnRun::Done => {}
        }
        // The pending step (`CSSubActionHandler::CommandStep` 0x007A1E40): COMMAND_PENDING asked of the scripts, or the
        // command's forced result taken.
        let swing = match crate::game::combat::attack::swing::attack_pending(f, object, target, ranged.is_some()) {
            Ok(swing) => swing,
            Err(status) => {
                self.end(f, host, object, status);
                return None;
            }
        };
        if ranged.is_some() {
            // The shot's step (sub-action 2, 0x007A6490) runs COMMAND_PENDING and then 0x007A4DD0, which queues the Aim, the
            // aim and the Fire (37, 6, 37) only when `Combat::LineOfSight` (0x0067C750, no start point given) sees the
            // target. Unseen, nothing is queued: the step answers 1, the command has no sub-actions left and ends with
            // success at the next step (StepCommands 0x0073D320, ClearCurrentCommand(1, ...)), no shot made.
            let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(f, object, target);
            if !host.shot_sight(ray, target) {
                self.end(f, host, object, SUCCESSFUL);
                return None;
            }
            return Some(self.shoot(f, host, object, swing));
        }
        self.swing(f, host, object, swing)
    }

    /// `CSSubActionHandler::AttackPendingTurn` (sub-action 13, 0x007A3440, [`crate::game::combat::attack::turn_toward::attack_pending_turn`]): COMMAND_PENDING,
    /// then the side clip (179 right, 180 left) played as sub-action 37 with its flag 2 and the yaw it turns to (float 2),
    /// the placement's share 0.25 (float 1, which `PlayAnimation` hands `ApplyAnimationPlacement`): the clip's root motion
    /// eases the facing there (`ApplyAnimationPlacement` 0x007A3370). Its blows are the clip's AttackImpact events, as a
    /// swing's; no reach, elevation or sight is tested, and the command's forced result is not passed to it. The
    /// sub-action's time is the row's `AnimationStepLength` (0x006957A0, `PlayAnimation` 0x007A4390 with flags 3 and 4
    /// clear: the clip and what it runs on into up to the first loop).
    fn pending_turn(mut self, f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32) -> Option<Self> {
        let now = host.now();
        let target = self.target;
        let turn = match crate::game::combat::attack::turn_toward::attack_pending_turn(f, object, target) {
            Ok(turn) => turn,
            Err(status) => {
                self.end(f, host, object, status);
                return None;
            }
        };
        let swing = f.world.get(object).map_or_else(Swing::default, |o| Swing {
            hands: o.creature.attack.hands,
            duration: o.creature.attack.duration,
            aim_loop: o.creature.attack.aim_loop,
            left: false,
        });
        if host.clip(turn.clip).is_none() {
            // No clip for the row: `CSSubActionHandler::PlayAnimation` 0x007A4390 answers -3 (`return 0xfffffffd` at its
            // `HasAnimName` test), the command fails.
            self.end(f, host, object, crate::game::combat::attack::swing::PLAY_REFUSED);
            return None;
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
        let events = host.swing_events(turn.clip);
        let impacts = swing_impacts(events.as_ref(), now, 1.0, seconds);
        let reacts = reactions(events.as_ref(), now, 1.0);
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        host.say(format!(
            "{now:.2} s: object {object} turn-attacks {target}: {results:?}, row {}, to {:.0} degrees",
            turn.clip, turn.facing
        ));
        self.turning = true;
        self.swing = Some(SwingState {
            swing,
            is_swing: false,
            melee: true,
            reacts,
            impacts,
            until: now + seconds,
            steps: Vec::new(),
            aim_wait: None,
            shot: None,
            away: crate::world::objects::scene::away(f.world, object),
        });
        Some(self)
    }

    /// The swing (`CSSubActionHandler::Swing` 0x007A87C0) once COMMAND_PENDING has answered or the command forces a result:
    /// the clip picked by the merged result and the hands' mask ([`crate::game::combat::attack::swing::swing_key`]; a result of 0 plays nothing and the
    /// swing is over at once, with no blow), played as `PlayAttackAnimationRow` (0x006A41A0) times it; then the lunge to the
    /// attacker's ring place ([`crate::game::combat::attack::swing::swing_lunge`]), whose ring with no room fails the swing -5 with its clip begun.
    fn swing(mut self, f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32, swing: Swing) -> Option<Self> {
        let now = host.now();
        let target = self.target;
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
            self.end(f, host, object, SUCCESSFUL);
            return None;
        }
        // The row of table 104 for the merged result and the hands that struck, never the attacker's last for that key
        // (`PickNonRepeating` 0x00A3AFE0, the call at 0x007A8A2D).
        let World { swing_rows, random, .. } = &mut *f.world;
        let row = swing_rows.pick(f.data, object, result, mask, random);
        // `HasAnimation(row)` else Attack v1 (0x006A41A0).
        let row = if host.clip(row).is_some() { row } else { ATTACK_SWING };
        let clip = host.clip(row);
        // Its time, speed and fade in, as the swing's play call works them out (0x006A41A0, [`crate::game::combat::attack::swing::swing_timing`]).
        let timing = crate::game::combat::attack::swing::swing_timing(swing.duration, clip, SWING_SECONDS);
        let (seconds, speed) = (timing.seconds, timing.speed);
        match clip {
            Some(_) => host.play_at(row, speed, timing.fade),
            None => host.play_pause(),
        }
        // The lunge, after the play (0x007A8A8E), only for a swing of some time (0x007A8A88 `JLE` past it): to the attacker's
        // ring place, at the space 0.0.
        let lunge = if seconds > 0.0 {
            crate::game::combat::melee_ring::with_own_stamp_lifted(host.grid(), object, |grid| {
                crate::game::combat::attack::swing::swing_lunge(f, object, target, &|p| {
                    crate::game::combat::melee_ring::ring_fits(grid, p, 0.0)
                })
            })
        } else {
            Ok(None)
        };
        match lunge {
            Err(status) => {
                self.end(f, host, object, status);
                return None;
            }
            Ok(Some(to)) => {
                host.say(format!("{now:.2} s: object {object} lunges to {to:.2?}"));
                host.lunge(object, to, speed);
            }
            Ok(None) => {}
        }
        // The blow lands at the clip's AttackImpact event, over the speed (the two-handed swings' too: event 1 at 1.07 to
        // 1.27 s); a clip whose events cannot be read at a fraction of the swing.
        let events = clip.and_then(|_| host.swing_events(row));
        let impacts = swing_impacts(events.as_ref(), now, speed, seconds);
        let reacts = reactions(events.as_ref(), now, speed);
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        host.say(format!(
            "{now:.2} s: object {object} swings at {target}: {results:?} as {result} (forced {forced}) for {seconds:.2} s, row {row}"
        ));
        self.swing = Some(SwingState {
            swing,
            is_swing: true,
            melee: true,
            reacts,
            impacts,
            until: now + seconds,
            steps: Vec::new(),
            aim_wait: None,
            shot: None,
            away: crate::world::objects::scene::away(f.world, object),
        });
        Some(self)
    }

    /// A ranged attacker's shot once in range and the scripts have answered (the attack's sub-action 2 then the steps
    /// `0x007A4DD0` queues, DAOLib src/dao/Animation.cpp): `Aim` (249) for the scripts' attack time where they set one
    /// (SetAttackDuration, for a humanoid), else at its own length; the aim wait, SetAimLoopDuration's seconds; then `Fire`
    /// (243) at its own length and its Withdraw, with which the command ends. The arrow is made at the load event and
    /// leaves at Fire's ProjectileFire event as its own object ([`super::fly_arrows`]), its blow landing when it arrives,
    /// after the command if need be.
    fn shoot(mut self, f: &mut Functions<'_>, host: &mut dyn AttackHost, object: u32, swing: Swing) -> Self {
        let now = host.now();
        let target = self.target;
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
        self.swing = Some(SwingState {
            swing,
            is_swing: false,
            melee: false,
            reacts: Vec::new(),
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
        });
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::carrier::recorded::Recorded;
    use crate::game::commands::ATTACK;
    use crate::game::commands::CommandData;
    use crate::world::state::object::ObjectType;

    impl AttackHost for Recorded {
        fn stop_movement(&mut self) {
            self.asked.push("stop_movement");
        }
        fn stand_at_end(&mut self) {
            self.asked.push("stand_at_end");
        }
        fn pause_at_end(&mut self) {
            self.asked.push("pause_at_end");
        }
        fn play_at(&mut self, row: i32, _speed: f32, _fade: Option<f32>) {
            self.asked.push("play_at");
            self.played.push(row);
        }
        fn play_pause(&mut self) {
            self.asked.push("play_pause");
        }
        fn swing_events(&self, row: i32) -> Option<SwingEvents> {
            self.swing_events.get(&row).cloned()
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
        fn evade(&mut self, target: u32) {
            self.evaded.push(target);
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
    /// result (0 for none), and the attack's state at its start.
    fn attacking(world: &mut World, forced: i32) -> (u32, u32, AttackState) {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let attacker = world.add(ObjectType::Creature, "attacker", "", area, HERE);
        let target = world.add(ObjectType::Creature, "target", "", area, HERE + Vec3::X);
        let command = CommandData {
            kind: ATTACK,
            ints: vec![forced],
            objects: vec![target],
            ..CommandData::default()
        };
        world.add_command(attacker, command);
        world.start_next(attacker);
        let command = world.get(attacker).unwrap().current.clone().unwrap();
        let f = Functions::new(world);
        let state = super::super::attack_start(&f, attacker, target, &command, 0.0).expect("an attack begins");
        (attacker, target, state)
    }

    /// A swing under way with one reaction and one blow of the main hand, whose record is `result` at `target`.
    fn swinging(target: u32, result: i32) -> SwingState {
        let mut swing = Swing::default();
        swing.hands[0].result = result;
        swing.hands[0].target = target;
        SwingState {
            swing,
            is_swing: true,
            melee: true,
            reacts: vec![Impact {
                at: 0.5,
                hand: Some(0),
                main_hand: true,
                done: false,
            }],
            impacts: vec![Impact {
                at: 1.0,
                hand: Some(0),
                main_hand: true,
                done: false,
            }],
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

    /// A command cleared under the attack (ClearAllCommands, a deathblow put in front) leaves nothing to carry out: the
    /// body is left as the shared end leaves it (0x00746A0C), and the attack is over.
    #[test]
    fn an_attack_no_longer_current_stands_as_the_shared_end_leaves_it() {
        let mut world = World::default();
        let (attacker, _, state) = attacking(&mut world, 0);
        world.clear_all_commands(attacker);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["stand_at_end"]);
        assert_eq!(host.lines.len(), 1);
    }

    /// Fixture tables: apr_base (2) names every row's CombatModelTree "combat_humanoid"; bitm_base (6) gives base item 10
    /// Type 6, a bow.
    const BOW_TABLES: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(6, "Type", 10, 6)],
        strings: &[(
            crate::TABLE_APPEARANCE,
            "CombatModelTree",
            crate::test_support::ANY,
            "combat_humanoid",
        )],
        ..crate::test_support::Tables::NONE
    };

    /// The attacker given a bow (base item 10 of [`BOW_TABLES`]) in its main hand.
    fn give_bow(world: &mut World, attacker: u32) {
        let bow = world.add(
            ObjectType::Item,
            "bow",
            "bow",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        world.get_mut(bow).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
            base_item: 10,
            stack: 1,
            ..Default::default()
        }));
        world
            .get_mut(attacker)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, bow);
    }

    /// `Commands::AttackEnd` (0x00746B30) runs for a cleared attack too, with its status COMMAND_FAILED_COMMAND_CLEARED
    /// (not 1, 0x00746B48): a ranged weapon's attacker (`HasRangedWeapon` 0x006A2AD0 is 1) has its pause played
    /// (slot 0xB0, row 1, 0x00746B7A), not the bare stand.
    #[test]
    fn attack_end_0x00746b30_a_cleared_ranged_attacker_plays_its_pause() {
        let mut world = World::default();
        let (attacker, _, state) = attacking(&mut world, 0);
        give_bow(&mut world, attacker);
        world.clear_all_commands(attacker);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        f.data = Some(&BOW_TABLES);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["pause_at_end"]);
    }

    /// `Commands::AttackEnd` (0x00746B30): a ranged weapon's attacker whose attack fails (the target gone, -7, not 1) has
    /// its pause played (0x00746B5A-0x00746B7A).
    #[test]
    fn attack_end_0x00746b30_a_ranged_attackers_failure_plays_its_pause() {
        let mut world = World::default();
        let (attacker, target, state) = attacking(&mut world, 0);
        give_bow(&mut world, attacker);
        world.destroy(target);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        f.data = Some(&BOW_TABLES);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["pause_at_end"]);
        assert!(
            host.lines
                .last()
                .unwrap()
                .ends_with(&format!(": {}", crate::game::combat::attack::TARGET_DESTROYED))
        );
    }

    /// `Commands::AttackEnd` (0x00746B30) asks the weapon as the attack ends (0x00746B50), not as it began: an attack begun
    /// as a melee one whose attacker holds a bow when it fails has the pause.
    #[test]
    fn attack_end_0x00746b30_asks_the_weapon_held_at_the_end() {
        let mut world = World::default();
        let (attacker, target, state) = attacking(&mut world, 0);
        assert!(state.ranged.is_none(), "begun as a melee attack");
        give_bow(&mut world, attacker);
        world.destroy(target);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        f.data = Some(&BOW_TABLES);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["pause_at_end"]);
    }

    /// `Commands::AttackEnd` (0x00746B30): where `HasRangedWeapon` (0x006A2AD0) is not 1 (a bow held but no rules tables,
    /// 0x006A2B04) the failed attack plays no pause (0x00746B58 taken): the body stands.
    #[test]
    fn attack_end_0x00746b30_no_ranged_weapon_plays_no_pause() {
        let mut world = World::default();
        let (attacker, target, state) = attacking(&mut world, 0);
        give_bow(&mut world, attacker);
        world.destroy(target);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["stand_at_end"]);
    }

    /// `Commands::AttackEnd` (0x00746B30): the status 1 skips the pause before the weapon is asked (0x00746B4C taken), so a
    /// ranged weapon's attacker whose attack succeeded is played none.
    #[test]
    fn attack_end_0x00746b30_a_ranged_attackers_success_plays_no_pause() {
        let mut world = World::default();
        let (attacker, target, mut state) = attacking(&mut world, 0);
        give_bow(&mut world, attacker);
        // A swing with nothing left but its end.
        let mut swing = swinging(target, crate::game::combat::attack::RESULT_MISS);
        swing.reacts.clear();
        swing.impacts.clear();
        state.swing = Some(swing);
        let mut host = Recorded { now: 2.0, ..host() };
        let mut f = Functions::new(&mut world);
        f.data = Some(&BOW_TABLES);
        assert!(
            crate::game::combat::attack::reach::has_ranged_weapon(&f, attacker),
            "the fixture's bow is a ranged weapon"
        );
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["stand_at_end"]);
        assert!(host.lines.last().unwrap().ends_with(&format!(": {SUCCESSFUL}")));
    }

    /// A use that has taken the attack's place plays its own clips: the attack lets its path go and plays nothing over it.
    #[test]
    fn an_attack_a_use_took_over_only_drops_its_path() {
        let mut world = World::default();
        let (attacker, target, state) = attacking(&mut world, 0);
        world.clear_all_commands(attacker);
        world.add_command(
            attacker,
            CommandData {
                kind: USE_ABILITY,
                ints: vec![1],
                objects: vec![target],
                ..CommandData::default()
            },
        );
        world.start_next(attacker);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["drop_path"]);
    }

    /// `AttackPrepare` (0x007A6150) and the approach before it fail -7 for a target gone: the command is ended with that
    /// status and the body stands (`AttackEnd` 0x00746B30 plays its pause only for a ranged weapon's failure).
    #[test]
    fn an_attack_whose_target_is_gone_ends_target_destroyed() {
        let mut world = World::default();
        let (attacker, target, state) = attacking(&mut world, 0);
        world.destroy(target);
        let mut host = host();
        let mut f = Functions::new(&mut world);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["stand_at_end"]);
        assert!(
            host.lines
                .last()
                .unwrap()
                .ends_with(&format!(": {}", crate::game::combat::attack::TARGET_DESTROYED))
        );
        assert_eq!(current_kind(f.world, attacker), None);
    }

    /// The approach's move update ends the attack with its status (0x007A9130's answer other than 0 or 1), and goes on
    /// while it answers 0; the first run that does not arrive draws over the legs (`SetWeaponState` 0x007A4F90 with its
    /// overlay, the call at 0x007AA76E).
    #[test]
    fn an_attack_out_of_reach_draws_on_the_move_and_walks_until_the_walk_ends() {
        let mut world = World::default();
        let (attacker, target, state) = attacking(&mut world, 0);
        world.get_mut(target).unwrap().position = HERE + Vec3::X * 6.0;
        let mut host = Recorded {
            grid: Some(open_ground()),
            ..host()
        };
        let mut f = Functions::new(&mut world);
        let state = state.carry_out(&mut f, &mut host, attacker);
        let state = state.unwrap_or_else(|| panic!("the walk goes on: {:?}", host.lines));
        assert_eq!(host.asked, ["overlay_stance", "walk"]);
        assert!(state.swing.is_none() && state.prepared.is_none());
        host.walk_ends = Some(crate::game::approach::TIMEOUT);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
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
        let (attacker, _, mut state) = attacking(&mut world, 1);
        // The approach is over (its sub-action answered 1).
        state.turning = true;
        let mut host = Recorded {
            stance: Some(1.0),
            grid: Some(open_ground()),
            ..host()
        };
        host.clips.insert(ATTACK_SWING, 2.0);
        let mut f = Functions::new(&mut world);
        let state = state
            .carry_out(&mut f, &mut host, attacker)
            .expect("the draw is waited for");
        assert_eq!(state.prepared, Some(1.0));
        assert_eq!(host.asked, ["stop_movement"]);
        host.now = 0.5;
        let state = state
            .carry_out(&mut f, &mut host, attacker)
            .expect("the draw is waited for");
        assert_eq!(host.asked, ["stop_movement", "stop_movement"]);
        // The draw over: the body faces +y and the target is along +x, so the controller is given the way.
        host.now = 1.0;
        host.asked.clear();
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the turn goes on");
        assert_eq!(host.asked, ["stop_movement", "turn_toward"]);
        assert!(state.swing.is_none());
        // Within a degree: the goal is let go and the forced result swings, the clip less its fade of a fifth.
        host.asked.clear();
        let state = state.carry_out(&mut f, &mut host, attacker);
        let state = state.unwrap_or_else(|| panic!("the swing plays: {:?}", host.lines));
        assert_eq!(host.asked, ["stop_movement", "turn_toward", "turn_done", "play_at"]);
        assert_eq!(host.played, [ATTACK_SWING]);
        let swing = state.swing.as_ref().expect("a swing");
        assert!(swing.is_swing && swing.melee);
        assert!((swing.until - (1.0 + 1.6)).abs() < 1e-6, "{}", swing.until);
        assert_eq!(state.prepared, Some(1.0), "the draw is asked for once");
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
    /// target), the approach over; its command result 1, as `COMMAND_PENDING` leaves it for the side turn attack.
    fn in_reach(world: &mut World, appearance: i32) -> (u32, u32, AttackState) {
        let (attacker, target, mut state) = attacking(world, 1);
        let a = world.get_mut(attacker).unwrap();
        a.appearance = appearance;
        a.command_result = 1;
        crate::test_support::set_health(world, target, 10.0);
        state.turning = true;
        (attacker, target, state)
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
    /// 0x007A61DC) before the draw (0x007A61EA) or any sub-action: the command ends, the body stands, nothing turns or plays.
    #[test]
    fn attack_prepare_0x007a6150_fails_a_dead_target_before_drawing() {
        let mut world = World::default();
        let (attacker, target, state) = in_reach(&mut world, 47);
        crate::test_support::set_health(&mut world, target, 0.0);
        let mut host = reach_host(Some(1.0));
        let mut f = Functions::new(&mut world);
        f.data = Some(&OGRE);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["stand_at_end"]);
        assert!(host.played.is_empty());
        assert!(
            host.lines
                .last()
                .unwrap()
                .ends_with(&format!(": {}", crate::game::combat::attack::TARGET_DESTROYED))
        );
    }

    /// The dead test is `ForScript_IsDead` (0x00695300 at 0x007A61D5): health at or below 0 for a target of any kind. A
    /// placeable with no health left fails -7 (0x007A646F) before the draw is asked for (0x007A61EA); one with health is
    /// prepared for, its draw waited for.
    #[test]
    fn attack_prepare_0x007a6150_fails_a_placeable_with_no_health_before_drawing() {
        for (health, goes_on) in [(0, false), (3, true)] {
            let mut world = World::default();
            let (attacker, creature, mut state) = in_reach(&mut world, 1);
            let area = world.get(creature).unwrap().area;
            let placeable = world.add(ObjectType::Placeable, "p", "p", area, HERE + Vec3::X);
            world.get_mut(placeable).unwrap().state.insert("health", health);
            state.target = placeable;
            let mut host = reach_host(Some(1.0));
            let mut f = Functions::new(&mut world);
            let state = state.carry_out(&mut f, &mut host, attacker);
            let drew = host.lines.iter().any(|l| l.contains("draws before its swing"));
            assert_eq!(drew, goes_on, "{health}: {:?}", host.lines);
            if goes_on {
                assert_eq!(state.expect("the draw is waited for").prepared, Some(1.0));
            } else {
                assert!(state.is_none(), "{health}");
                assert!(host.asked.contains(&"stand_at_end"));
                assert!(
                    host.lines
                        .last()
                        .unwrap()
                        .ends_with(&format!(": {}", crate::game::combat::attack::TARGET_DESTROYED))
                );
            }
            assert!(host.played.is_empty());
        }
    }

    /// The standing draw is asked for first (`SetWeaponState(1, overlay 0)` at 0x007A61EA) and the side turn attack queued
    /// behind it waits for it: nothing plays until the draw's clip is over.
    #[test]
    fn attack_prepare_0x007a6150_the_side_attack_waits_for_the_draw() {
        let mut world = World::default();
        let (attacker, _, state) = in_reach(&mut world, 47);
        let mut host = reach_host(Some(1.0));
        let mut f = Functions::new(&mut world);
        f.data = Some(&OGRE);
        let state = state
            .carry_out(&mut f, &mut host, attacker)
            .expect("the draw is waited for");
        assert_eq!(state.prepared, Some(1.0));
        assert!(host.played.is_empty());
        host.now = 0.5;
        let state = state
            .carry_out(&mut f, &mut host, attacker)
            .expect("the draw is waited for");
        assert!(host.played.is_empty());
        host.now = 1.0;
        let state = state.carry_out(&mut f, &mut host, attacker);
        assert!(state.is_some_and(|s| s.swing.is_some()), "{:?}", host.lines);
        assert!(side_turned(&host));
    }

    /// A ranged attack (int 1 == 1, 0x007A61FE) turns to face and shoots (39, 2): never the side turn attack, even for an
    /// appearance with `HasTurnAttacks` and a target 90 degrees off.
    #[test]
    fn attack_prepare_0x007a6150_a_ranged_attack_never_strikes_to_the_side() {
        let mut world = World::default();
        let (attacker, _, mut state) = in_reach(&mut world, 47);
        state.ranged = Some(20.0);
        let mut host = reach_host(None);
        let mut f = Functions::new(&mut world);
        f.data = Some(&OGRE);
        let state = state.carry_out(&mut f, &mut host, attacker);
        assert!(
            state.is_some_and(|s| s.swing.is_none()),
            "the turn goes on: {:?}",
            host.lines
        );
        assert!(host.asked.contains(&"turn_toward"));
        assert!(!side_turned(&host));
    }

    /// A melee attacker with `HasTurnAttacks` and its target 90 degrees off queues the side turn attack alone (13,
    /// 0x007A644C): it plays the side clip (the target on its right, 179) with no turn to face and no swing clip.
    #[test]
    fn attack_prepare_0x007a6150_strikes_a_side_target_with_the_turn_attack_alone() {
        let mut world = World::default();
        let (attacker, _, state) = in_reach(&mut world, 47);
        let mut host = reach_host(None);
        let mut f = Functions::new(&mut world);
        f.data = Some(&OGRE);
        let state = state.carry_out(&mut f, &mut host, attacker);
        assert!(state.is_some_and(|s| s.swing.is_some()), "{:?}", host.lines);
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
            let (attacker, target, state) = in_reach(&mut world, appearance);
            world.get_mut(target).unwrap().position = at;
            let mut host = reach_host(None);
            // The host's body faces as the world's does, +y.
            host.orientation = Some(Vec3::Y);
            let mut f = Functions::new(&mut world);
            f.data = Some(&OGRE);
            let mut state = state.carry_out(&mut f, &mut host, attacker);
            // The turn, then the swing within a degree.
            for _ in 0..2 {
                if state.as_ref().is_some_and(|s| s.swing.is_none()) {
                    state = state.unwrap().carry_out(&mut f, &mut host, attacker);
                }
            }
            assert!(
                state.is_some_and(|s| s.swing.is_some()),
                "{appearance}: {:?}",
                host.lines
            );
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
            let (attacker, target, state) = in_reach(&mut world, 47);
            world.get_mut(target).unwrap().position = start;
            let mut host = reach_host(Some(1.0));
            host.orientation = Some(Vec3::Y);
            let state = {
                let mut f = Functions::new(&mut world);
                f.data = Some(&OGRE);
                state
                    .carry_out(&mut f, &mut host, attacker)
                    .expect("the draw is waited for")
            };
            world.get_mut(target).unwrap().position = moved;
            host.now = 1.0;
            let mut f = Functions::new(&mut world);
            f.data = Some(&OGRE);
            let _ = state.carry_out(&mut f, &mut host, attacker);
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
    /// swings' table `data`; answers the swing's state.
    fn swing_played(host: &mut Recorded, data: &dyn crate::world::game::Data) -> AttackState {
        let mut world = World::default();
        let (attacker, _, mut state) = attacking(&mut world, 1);
        state.turning = true;
        host.stance = Some(1.0);
        host.grid = Some(open_ground());
        let mut f = Functions::new(&mut world);
        f.data = Some(data);
        let mut state = state.carry_out(&mut f, host, attacker).expect("the draw is waited for");
        for now in [1.0, 1.0] {
            host.now = now;
            state = state.carry_out(&mut f, host, attacker).expect("the turn goes on");
        }
        state
    }

    /// `PlayAttackAnimationRow` (0x006A41A0): a picked row the creature has no node for (`HasAnimation` false, 0x006A41B4)
    /// plays Attack v1 (row 0x6B) instead, timed by Attack v1's clip.
    #[test]
    fn a_swing_row_the_creature_lacks_plays_attack_v1_timed_by_its_clip() {
        let mut host = host();
        host.clips.insert(ATTACK_SWING, 2.0);
        let state = swing_played(&mut host, &one_hit_row(ATTACK_SWING + 1));
        assert_eq!(host.played, [ATTACK_SWING]);
        let swing = state.swing.as_ref().expect("a swing");
        // Attack v1's 2000 ms less its fade of 400 ms, from the swing's start at 1.0 s.
        assert!((swing.until - (1.0 + 1.6)).abs() < 1e-6, "{}", swing.until);
    }

    /// A picked row the creature has is played as given and timed by its own clip, not Attack v1's.
    #[test]
    fn a_swing_row_the_creature_has_plays_itself_timed_by_its_own_clip() {
        let row = ATTACK_SWING + 1;
        let mut host = host();
        host.clips.insert(ATTACK_SWING, 2.0);
        host.clips.insert(row, 1.0);
        let state = swing_played(&mut host, &one_hit_row(row));
        assert_eq!(host.played, [row]);
        let swing = state.swing.as_ref().expect("a swing");
        // 1000 ms less its fade of 200 ms.
        assert!((swing.until - (1.0 + 0.8)).abs() < 1e-6, "{}", swing.until);
    }

    /// A swing under way: a hand's miss asks its target's evade at the clip's reaction event (0x006AB040), its blow is
    /// struck at the impact event, and the command ends in success when the swing's time is out, not before.
    #[test]
    fn a_swing_asks_the_evade_of_a_miss_strikes_at_its_impact_and_ends_at_its_time() {
        let mut world = World::default();
        let (attacker, target, mut state) = attacking(&mut world, 0);
        let swing = swinging(target, crate::game::combat::attack::RESULT_MISS);
        // The creature's own record: what the reaction and the impact read as they fall (0x006AB040, 0x006A6230).
        world.get_mut(attacker).unwrap().creature.attack.hands = swing.swing.hands;
        state.swing = Some(swing);
        let mut host = Recorded { now: 0.6, ..host() };
        let mut f = Functions::new(&mut world);
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the swing goes on");
        assert_eq!(host.evaded, [target]);
        assert!(host.lines.is_empty(), "no blow yet");
        host.now = 1.1;
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the swing goes on");
        assert_eq!(host.evaded, [target], "a reaction is raised once");
        assert_eq!(host.lines.len(), 1, "the blow is struck");
        assert!(state.swing.as_ref().unwrap().impacts[0].done);
        assert_eq!(current_kind(f.world, attacker), Some(ATTACK));
        host.now = 2.0;
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert_eq!(host.asked, ["stand_at_end"]);
        assert!(host.lines.last().unwrap().ends_with(&format!(": {SUCCESSFUL}")));
    }

    /// `CSSubActionHandler::Swing` (0x007A87C0) tests its attacker before the wait on every run (0x007A8830 before 0x007A8867):
    /// an attacker disabled mid-clip (its effects' bit 4) ends the swing -8, its blow not yet struck never landing.
    #[test]
    fn swing_0x007a87c0_an_attacker_disabled_mid_clip_ends_minus_eight() {
        let mut world = World::default();
        let (attacker, target, mut state) = attacking(&mut world, 0);
        state.swing = Some(swinging(target, 1));
        world
            .get_mut(attacker)
            .unwrap()
            .effects
            .push(crate::game::effects::EffectData {
                flags: crate::game::combat::attack::swing::FLAG_SWING_DISABLED,
                ..Default::default()
            });
        let mut host = Recorded { now: 0.6, ..host() };
        let mut f = Functions::new(&mut world);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        let disabled = crate::game::combat::ability::DISABLED;
        assert!(
            host.lines.last().unwrap().ends_with(&format!(": {disabled}")),
            "{:?}",
            host.lines
        );
        assert_eq!(current_kind(f.world, attacker), None, "the command is over");
    }

    /// A later run of the swing (its flag 0 set, 0x007A8867 `JNZ 0x007a8bb0`) only waits its time out (`RemainingMs`
    /// 0x007A1AE0): the target is not asked again, so a target that dies mid-clip leaves the swing to go on, and it ends in
    /// success once its time is over.
    #[test]
    fn swing_0x007a87c0_a_later_run_waits_without_testing_the_target() {
        let mut world = World::default();
        let (attacker, target, mut state) = attacking(&mut world, 0);
        state.swing = Some(swinging(target, 1));
        world.set_dead_for_test(target, true);
        let mut host = Recorded { now: 0.6, ..host() };
        let mut f = Functions::new(&mut world);
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the swing goes on");
        assert_eq!(current_kind(f.world, attacker), Some(ATTACK));
        host.now = 1.5;
        let state = state
            .carry_out(&mut f, &mut host, attacker)
            .expect("still within its time");
        host.now = 2.0;
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert!(host.lines.last().unwrap().ends_with(&format!(": {SUCCESSFUL}")));
    }

    /// A swing whose key merges to a result of 0 (0x007A8991 `JZ 0x007a8a7f`) plays no clip: its time stays 0 and flag 0
    /// clear, so the run answers 1 at once (0x007A8BB0, `RemainingMs` 0) and the attack ends in success, with no lunge.
    #[test]
    fn swing_0x007a87c0_a_result_of_zero_plays_nothing_and_ends_at_once() {
        let mut world = World::default();
        let (attacker, _, state) = attacking(&mut world, 0);
        let mut host = Recorded { now: 1.0, ..host() };
        let mut f = Functions::new(&mut world);
        assert!(state.swing(&mut f, &mut host, attacker, Swing::default()).is_none());
        assert!(host.played.is_empty(), "{:?}", host.played);
        assert!(host.lunges.is_empty());
        assert!(!f.world.get(attacker).unwrap().creature.lunging);
        assert!(host.lines.last().unwrap().ends_with(&format!(": {SUCCESSFUL}")));
    }

    /// A hit asks no evade (`PlayMissEvadeReaction` 0x006AAE20 is reached for a miss's record alone).
    #[test]
    fn a_swing_that_hits_asks_no_evade() {
        let mut world = World::default();
        let (attacker, target, mut state) = attacking(&mut world, 0);
        state.swing = Some(swinging(target, 1));
        let mut host = Recorded { now: 0.6, ..host() };
        let mut f = Functions::new(&mut world);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_some());
        assert!(host.evaded.is_empty());
    }

    /// A shot's arrow is made at its load event and shown held each frame until it leaves (0x006B6F60, 0x007E6F70); at
    /// its launch it becomes its own object, the planned blow going with it, and the command ends at its own time with
    /// the arrow still away (0x007A4DD0's steps; DAOLib dev/COMBAT.md, "An arrow's flight").
    #[test]
    fn a_shots_arrow_is_held_from_its_load_and_is_its_own_from_its_launch() {
        let mut world = World::default();
        let (attacker, target, mut state) = attacking(&mut world, 0);
        let mut shot = swinging(target, 1);
        shot.is_swing = false;
        shot.melee = false;
        shot.reacts.clear();
        shot.impacts[0] = Impact {
            at: 3.0,
            hand: None,
            main_hand: true,
            done: false,
        };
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
        state.swing = Some(shot);
        let mut host = Recorded { now: 0.5, ..host() };
        let mut f = Functions::new(&mut world);
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the aim goes on");
        assert!(host.held.is_empty(), "not made before its load");
        host.now = 1.2;
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the aim goes on");
        host.now = 1.4;
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the aim goes on");
        assert_eq!(host.held, [9, 9], "shown held each frame");
        assert!(state.swing.as_ref().unwrap().shot.as_ref().unwrap().held);
        // No main hand item and no ammunition: the offset +0x4F0 is the 0.0 the load starts with (0x006B6F99), so the arrow
        // hangs at the hold node's origin, and a crust +0x4AC of 0 places nothing (the JZ at 0x007E706C).
        assert_eq!(host.held_at, [(Vec3::ZERO, 0); 2]);
        host.now = 2.1;
        let state = state.carry_out(&mut f, &mut host, attacker).expect("Fire plays on");
        assert!(state.swing.as_ref().unwrap().shot.is_none());
        assert!(
            state.swing.as_ref().unwrap().impacts.is_empty(),
            "the blow is the arrow's"
        );
        assert_eq!(host.away.len(), 1);
        let away = &host.away[0];
        assert!(away.shot.launched && away.shot.arrow.is_some());
        assert_eq!((away.target, away.impact.at), (target, 3.0));
        // Heard from above the shooter's feet to above the target's.
        let above = Vec3::Z * PROJECTILE_HEIGHT;
        assert_eq!(host.launched, [(HERE + above, HERE + Vec3::X + above)]);
        host.now = 2.5;
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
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
        let (attacker, target, mut state) = attacking(&mut world, 0);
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
        state.swing = Some(shooting(target, 1));
        let data = BOWS;
        let mut host = Recorded { now: 1.2, ..host() };
        {
            let mut f = Functions::new(&mut world);
            f.data = Some(&data);
            state = state.carry_out(&mut f, &mut host, attacker).expect("the aim goes on");
        }
        assert_eq!(host.held_at, [(Vec3::new(0.0, 0.0, OFFSET), CRUST)]);
        // The projectile keeps the crust its load stored at +0x4AC (0x006B7101), whatever the ammunition's local becomes.
        world
            .get_mut(arrows)
            .unwrap()
            .locals
            .ints
            .insert("ITEM_CRUST".into(), 0);
        host.now = 1.4;
        let mut f = Functions::new(&mut world);
        f.data = Some(&data);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_some());
        assert_eq!(host.held_at, [(Vec3::new(0.0, 0.0, OFFSET), CRUST); 2]);
    }

    /// A shot under way at `target`, its main hand's record `result`: its arrow (row 7, key 9) loaded at 1 s and launched
    /// at 2 s, its blow at 3 s.
    fn shooting(target: u32, result: i32) -> SwingState {
        let mut shot = swinging(target, result);
        shot.is_swing = false;
        shot.melee = false;
        shot.reacts.clear();
        shot.impacts[0] = Impact {
            at: 3.0,
            hand: None,
            main_hand: true,
            done: false,
        };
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
        let (attacker, target, mut state) = attacking(&mut world, 0);
        world.get_mut(attacker).unwrap().creature.attack.hands = records(target);
        state.swing = Some(shooting(target, 1));
        let mut host = Recorded { now: 0.5, ..host() };
        let mut f = Functions::new(&mut world);
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the aim goes on");
        assert_eq!(
            f.world.get(attacker).unwrap().creature.attack.hands,
            records(target),
            "nothing before the load"
        );
        host.now = 1.2;
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the aim goes on");
        let hands = f.world.get(attacker).unwrap().creature.attack.hands;
        assert_eq!(hands[0], crate::game::combat::attack::combat_data::Hand::RESET);
        assert_eq!(
            (hands[0].result, hands[0].target, hands[0].effect),
            (0, crate::scripting::value::OBJECT_INVALID, -1)
        );
        assert_eq!(hands[1], records(target)[1], "the off hand's record is not touched");
        // The projectile keeps the record as it was.
        let s = state.swing.as_ref().unwrap();
        assert_eq!((s.swing.hands[0].result, s.swing.hands[0].target), (1, target));
    }

    /// The load pushes the made projectile on the back of the creature's queue and sets the look-at's loaded parts
    /// (0x006B72B5..0x006B72EE), once for the shot, however many frames it is held.
    #[test]
    fn a_shots_load_queues_its_arrow_and_sets_the_look_at_once() {
        let mut world = World::default();
        let (attacker, target, mut state) = attacking(&mut world, 0);
        world.get_mut(attacker).unwrap().creature.loaded.queue.push(3);
        state.swing = Some(shooting(target, 1));
        let mut host = Recorded { now: 1.2, ..host() };
        let mut f = Functions::new(&mut world);
        let state = state.carry_out(&mut f, &mut host, attacker).expect("the aim goes on");
        host.now = 1.4;
        state.carry_out(&mut f, &mut host, attacker).expect("the aim goes on");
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
        let (attacker, target, mut state) = attacking(&mut world, 0);
        world.get_mut(attacker).unwrap().creature.attack.hands = records(target);
        let mut shot = shooting(target, 1);
        shot.shot = None;
        state.swing = Some(shot);
        let mut host = Recorded { now: 1.2, ..host() };
        let mut f = Functions::new(&mut world);
        state.carry_out(&mut f, &mut host, attacker).expect("the shot goes on");
        let o = f.world.get(attacker).unwrap();
        assert_eq!(o.creature.attack.hands, records(target));
        assert!(o.creature.loaded.queue.is_empty());
        assert!(!o.creature.loaded.look_loaded);
        assert!(host.held.is_empty());
    }

    /// With the attack no longer the current command, the load event makes nothing (0x006B6F7B): no arrow held, none
    /// queued, the look-at not loaded.
    #[test]
    fn a_shot_whose_command_is_gone_loads_nothing() {
        let mut world = World::default();
        let (attacker, target, mut state) = attacking(&mut world, 0);
        state.swing = Some(shooting(target, 1));
        world.clear_all_commands(attacker);
        let mut host = Recorded { now: 1.2, ..host() };
        let mut f = Functions::new(&mut world);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        let loaded = &f.world.get(attacker).unwrap().creature.loaded;
        assert!(loaded.queue.is_empty() && !loaded.look_loaded);
        assert!(host.held.is_empty());
    }

    /// The shot's step (0x007A6490, then 0x007A4DD0) queues nothing for a target the level's ray does not see: the
    /// command ends in success with no shot made.
    #[test]
    fn a_target_not_seen_is_not_shot_at_and_the_command_ends_in_success() {
        let mut world = World::default();
        let (attacker, _, mut state) = attacking(&mut world, 1);
        state.ranged = Some(20.0);
        // The approach and the turn are over, nothing to draw.
        state.turning = true;
        state.prepared = Some(0.0);
        let mut host = Recorded {
            blind: true,
            orientation: Some(Vec3::X),
            ..host()
        };
        let mut f = Functions::new(&mut world);
        assert!(state.carry_out(&mut f, &mut host, attacker).is_none());
        assert!(host.played.is_empty() && host.away.is_empty());
        assert!(host.lines.last().unwrap().ends_with(&format!(": {SUCCESSFUL}")));
    }
}
