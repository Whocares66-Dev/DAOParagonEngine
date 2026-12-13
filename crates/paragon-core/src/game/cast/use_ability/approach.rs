use super::{CastPhase, Casting, PROPERTY_MANA_STAMINA, UseHost, current_of};
use crate::game::Game;
use crate::game::approach::{Approach, Ranged, approach_timeout};
use crate::game::carrier::turn_to_face;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::{sub_action_begin, sub_action_pending_done};
use crate::game::combat::attack::{line_of_sight, turn_toward};
use crate::game::combat::melee_ring;
use crate::game::commands::{CommandData, SUBACTION_PENDING, SUCCESSFUL, USE_ABILITY};
use crate::game::effects::{animation, engine_adds};
use crate::game::swing::NO_SPACE;
use crate::math::Vec3;
use crate::world::World;
use crate::world::objects::scene;

impl Casting {
    /// The use begun: the checks, then its state; or the command ended at once.
    pub fn begin(game: &mut Game<'_>, host: &mut dyn UseHost, object: u32, command: &CommandData) -> Option<Self> {
        let now = host.now();
        let ability = command.ints.first().copied().unwrap_or(0);
        // An object 0 no object answers is a use on the ground at the command's vector 0 (`use_target`).
        let target = crate::game::combat::ability::use_target(
            game.world,
            command
                .objects
                .first()
                .copied()
                .unwrap_or(crate::scripting::value::OBJECT_INVALID),
        );
        let point = command.location.map_or(Vec3::ZERO, |l| l.position);
        // The item an item ability is used from: the command's object 1, else found by its string 0's tag
        // (CommandUseAbility's sAbilitySourceItemTag; the UseAbility step, 0x00743F50).
        let given = command
            .objects
            .get(1)
            .copied()
            .unwrap_or(crate::scripting::value::OBJECT_INVALID);
        let tag = command.strings.first().map_or("", String::as_str);
        if tag.is_empty() {
            host.say(format!(
                "{now:.2} s: object {object} begins command {USE_ABILITY} {:?} {:?}: ability {ability} at {target}",
                command.ints, command.floats,
            ));
        } else {
            host.say(format!(
                "{now:.2} s: object {object} begins command {USE_ABILITY} {:?} {:?}: ability {ability} at {target} with item {tag:?}",
                command.ints, command.floats,
            ));
        }
        let checked = (|| {
            let (mut row, item) = crate::game::combat::ability::check_use_why(game, object, ability, tag, given)?;
            // An archer's shot (Flags bit 0) flies the weapon's projectile, any other its own (0x006B71B8).
            row.projectile = crate::game::combat::attack::reach::ability_projectile(game, object, &row);
            // The engine's target test (0x00742E00), for every use (0x00744191-0x007441D4): a neutral target is no
            // hostile ability's, and no target only a ground ability's; the command ends at once with no mana spent.
            if !crate::game::combat::ability::target_valid(game.world, object, target, row.target_type) {
                return Err((-1, "the target is not valid for the ability's target type".to_owned()));
            }
            let reach = if target == object {
                None
            } else if row.range == 0 && game.world.get(target).is_some() {
                Some(crate::game::combat::attack::reach::reach(
                    game.world,
                    game.tables,
                    object,
                    target,
                ))
            } else if row.range == 0 && target == crate::scripting::value::OBJECT_INVALID && command.location.is_some()
            {
                // A Range 0 use at a ground point: sub-action 14 with floats 0 and 1 left 0, so it walks to within 0.05
                // m of the point (0x00743F50, 0x007A99B0; DAOLib dev/ABILITIES.md, "The ground target" [C]).
                Some(0.0)
            } else {
                Some(
                    row.reach(game.tables)
                        .unwrap_or(crate::game::combat::ability::MAX_RANGE),
                )
            };
            let tables = game.tables;
            let (loops, loop_anim, flight, stance) = (
                row.conjure_loops(tables),
                row.conjure_loop_anim(tables),
                crate::game::combat::ability::Flight::read(tables, row.projectile),
                crate::game::combat::ability::ability_stance(game.world, tables, object, ability),
            );
            // The conjure's loop clip counts only where it loops on the caster (`IsAnimationLooping`, 0x0074462A).
            let looping = loop_anim.is_some_and(|r| animation::animation_loops(game.world, tables, object, r));
            let moves = crate::game::combat::ability::use_moves(game.world, game.tables, object, target);
            Ok((row, item, reach, loops, loop_anim, flight, stance, looping, moves))
        })();
        let (row, item, reach, loops, loop_anim, flight, stance, looping, moves) = match checked {
            Ok(c) => c,
            Err((status, why)) => {
                // A refusal queues no sub-action (`Commands::UseAbilityStart` 0x00743F50), and a command with none ends
                // in success at the next step (`CCObject::StepCommands` 0x0073D320). Eluvian: Deadly Strike ordered at
                // a neutral creature ended `success` one frame after it began.
                let tables = game.tables;
                game.world.complete(tables, object, SUCCESSFUL);
                // Why: the checks' own reason, else the target's validity for the ability's TargetType.
                host.say(format!(
                    "{now:.2} s: object {object} may not use ability {ability}: {status} ({why})"
                ));
                return None;
            }
        };
        // The step's checks passed: it writes the target at the creature's combat data +4 (0x00744204), before the
        // approach.
        let chosen = Some(target).filter(|&t| game.world.get(t).is_some());
        if let Some(o) = game.world.creature_mut(object) {
            o.combat.ability_target_chosen(object, chosen);
        }
        let melee = target != object && row.range == 0 && game.world.get(target).is_some();
        // The conjure's length, its clip's speed and its visual effect, all made by the builder before the approach
        // (`Commands::UseAbilityStart` 0x00743F50: 0x007445D6..0x0074479A): the start clip's length, the loop clip's
        // where it loops, `loops` of it, or the command's time. Each clip is measured by `CCCreature::AnimationLength`
        // (0x00694E50, called at 0x007445F8 and 0x0074460B).
        let start = host.animation_length(game.world, object, row.conjure_anim);
        let looped = loop_anim
            .filter(|_| looping)
            .map(|r| host.animation_length(game.world, object, r));
        let command_time = command.floats.first().copied().unwrap_or(-1.0);
        let (conjure, effect, conjure_speed) = if row.conjure_anim > 0 {
            let seconds = crate::game::combat::ability::conjure_seconds(start, looped, loops, command_time);
            let speed = crate::game::combat::ability::conjure_speed(start, looped, seconds);
            let ms = crate::game::combat::ability::conjure_effect_ms(seconds, speed);
            let effect = engine_adds::add_conjure_effect(game, object, row.conjure_vfx, ability, ms);
            (seconds, effect, speed)
        } else {
            // No ConjureAnim: the builder's conjure block is skipped whole, whatever the command's time.
            (0.0, 0, 1.0)
        };
        Some(Self {
            command: command.id,
            ability,
            target,
            point,
            seen: point,
            // `UseAbilityStart` (0x00743F50): the target there (its +0x120), else the command's own vector 0.
            vector: game
                .world
                .object(target)
                .and(game.world.place(target))
                .map_or(point, |o| o.position),
            item,
            row,
            reach,
            melee,
            loop_anim,
            flight,
            stance,
            moves,
            conjure,
            conjure_effect: effect,
            conjure_speed,
            walked_off: false,
            turning: false,
            approach_begun: false,
            turn_begun: false,
            aim_fire: false,
            approach: Approach::new(now, approach_timeout(command)),
            phase: CastPhase::Approach,
            load: None,
            loaded: None,
            shot: None,
            away: scene::away(game.world, object),
        })
    }

    /// Where the use is aimed: the target's place, else the ground point; none for a target gone or dead, unless the
    /// builder let its approach go to a dead one ([`crate::game::combat::ability::AbilityRow::approach_allows_dead`],
    /// the approach's flag 13: a use on a body, as a revival's).
    pub(super) fn aim(&self, world: &World) -> Option<Vec3> {
        if self.target == crate::scripting::value::OBJECT_INVALID {
            return Some(self.point);
        }
        world
            .place(self.target)
            .filter(|_| self.row.approach_allows_dead() || !world.creature_dead(self.target))
            .map(|o| o.position)
    }

    /// Draws or sheathes the ability's stance once when the approach starts walking (`SetWeaponState`, 0x007A9B7E /
    /// 0x007AA48C).
    fn begin_walk_stance(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) {
        if !self.walked_off {
            self.walked_off = true;
            if let Some(drawn) = self.stance {
                host.overlay_stance(game.world, object, drawn);
            }
        }
    }

    /// Whether the caster has sight to its approach target (flag 7 of `UseAbilityStart` 0x00743F50: set only when
    /// `row.range != 0` and the row's own `Projectile` column is non-zero, 0x00744387). A ground point uses
    /// `Combat::LineOfSightToPoint` (0x0067C700, `point_sight_ray`), an object target uses `Combat::LineOfSight`
    /// (0x0067C750, `attack_sight_ray`).
    fn approach_sight(&self, game: &mut Game<'_>, host: &dyn UseHost, object: u32, there: Vec3) -> bool {
        if self.row.range == 0 || !self.row.approach_sight {
            return true;
        }
        if self.target == crate::scripting::value::OBJECT_INVALID {
            line_of_sight::point_sight_ray(game.world, object, there).is_some_and(|ray| host.point_sight(ray))
        } else {
            let ray = line_of_sight::attack_sight_ray(game, object, self.target);
            host.shot_sight(ray, self.target)
        }
    }

    /// One run of the use's approach (sub-action 4 for a melee use, 15 for another object, 14 for a point:
    /// `UseAbilityStart` 0x00743F50): -7 for a target gone (or dead, unless the row lets its approach go to a dead
    /// one); a melee use walks to its place on the target's melee ring, as an attack does (-5 where the ring has no
    /// room); any other to within its reach. Done at the arrival, the caster stopped where it stands.
    pub fn approach_run(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let target = self.target;
        let Some(there) = self.aim(game.world) else {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        };
        let ground = target == crate::scripting::value::OBJECT_INVALID;
        // `ApproachTargetValid` (0x007A59C0), which the approaches to an object (sub-actions 4 and 15) open with on
        // every run: a target in another area than the caster's, or the caster itself, is -7 too. The approach to a
        // point (14) has no target to test.
        if !ground && crate::game::approach::elsewhere_or_itself(game.world, object, target) {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        }
        // `CSSubActionHandler::MoveToLocation` (0x007A99B0 at 0x007A9A6C): grounds vector 0 via `CCArea::GroundHeight`
        // before both the first-run `LineOfSightToPoint` (0x007A9B1B) and `MoveUpdate`'s sight check (0x007A9130).
        let there = if ground {
            there.xy().extend(game.tables.ground_height(there).unwrap_or(there.z))
        } else {
            there
        };
        self.seen = there;
        // The approach's sub-action takes its first step (`CSSubActionHandler::Execute` 0x007A7300 begins every
        // sub-action's progress).
        if !self.approach_begun {
            self.approach_begun = true;
            let kind = crate::game::combat::ability::approach_kind(self.row.range, ground);
            sub_action_begin(game.world, object, kind, 0);
        }
        let here = host.here();
        let stop_left = host.stop_left(game.world, object);
        if self.melee {
            let Some(place) = melee_ring::melee_place(game.world, game.tables, object, target) else {
                return self.end(host, object, NO_SPACE);
            };
            let goal = self.approach.melee_goal(here.xy(), place, stop_left);
            let check_reach = !self.approach.begun
                || self.approach.goal.is_none_or(|prev| prev != goal)
                || self.approach.stall.is_stalling();
            let arrived = melee_ring::on_place(here.xy(), goal)
                || (check_reach && melee_ring::in_melee_reach(game.world, game.tables, object, target, place));
            if arrived {
                host.stand();
                return Answer::Done;
            }
            self.begin_walk_stance(game, host, object);
            // `ApproachMelee` (sub-action 4): look-ahead only toward a creature, flag 1 set so it runs on a long path.
            let look_ahead = game
                .world
                .get(target)
                .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
            return match host.walk(game, &mut self.approach, object, place, look_ahead, stop_left, true) {
                Some(status) => self.end(host, object, status),
                None => Answer::GoingOn,
            };
        }
        let Some(reach) = self.reach else {
            host.stand();
            return Answer::Done;
        };
        // Sub-action 15 (`ApproachRanged` 0x007AA200) or 14 (`MoveToLocation` 0x007A99B0): pre-walk first-run arrival
        // check (`WithinBand && los`), then `MoveUpdate` (0x007A9130): `RequestPath` (`host.walk`) runs before the
        // sight-band cut/give-up check so a barred (-9) or failed (-4) search ends the approach first.
        let sees = self.approach_sight(game, host, object, there);
        let spaces = crate::game::combat::attack::reach::ranged_spaces(game.world, game.tables, object, target);
        let run = Ranged {
            here: here.xy(),
            target: there.xy(),
            most: reach,
            least: 0.0,
            sight: sees,
            spaces,
            stop_left,
        };
        if self
            .approach
            .ranged_prepare(&run, || host.ranged_goal(game, object, here.xy(), there, reach, 0.0))
        {
            host.stand();
            return Answer::Done;
        }
        let goal = self.approach.band_goal().unwrap_or(there.xy());
        self.begin_walk_stance(game, host, object);
        if let Some(status) = host.walk(game, &mut self.approach, object, goal, false, stop_left, true) {
            return self.end(host, object, status);
        }
        if self.approach.search.is_none() && self.approach.ranged_check(host.here().xy(), sees, spaces) {
            host.stand();
            return Answer::Done;
        }
        Answer::GoingOn
    }

    /// One run of the use's turn (sub-action 39 for an object target, 40 for a point: `CSSubActionHandler::TurnToward`
    /// 0x007A51F0, [`turn_to_face`], as the attack's turn): within a degree nothing to do; else `SetDesiredFacing`
    /// gives the movement controller its state 4 (out of the first 30 degrees its turn clip, 59 or 61, at 120 degrees a
    /// second, 240 with the combat flag, else the fast turn), and the step goes on while the angle before the step is
    /// over a degree; -8 with the effects' bit 2 (0x007A5301). Vanilla's Heal on Wynne facing away takes 85 ms + 4.2 ms
    /// a degree longer than facing the target (Eluvian: 269 ms at 55 degrees, 473 at 117, 635 at 160, 703 at 180). The
    /// goal: a point's own (TurnToPoint, 0x007A6AF0); an object's (TurnToObject, 0x007A69E0, `turn_goal`) its position
    /// for an owner with a ranged weapon, else its strike point as seen from the owner, none failing -1.
    pub fn turn_run(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let Some(there) = self.aim(game.world) else {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        };
        let ground = self.target == crate::scripting::value::OBJECT_INVALID;
        if !self.turn_begun {
            self.turn_begun = true;
            sub_action_begin(game.world, object, crate::game::combat::ability::turn_kind(ground), 0);
        }
        let goal = if ground {
            there
        } else {
            match turn_toward::turn_goal(game, object, self.target) {
                Some(goal) => goal,
                None => return self.end(host, object, crate::game::combat::attack::FAILED),
            }
        };
        // TurnToObject makes its way unit (0x007A6AB5,
        // [`crate::game::combat::attack::turn_toward::turn_to_object_way`]), TurnToPoint its own (0x007A6B64,
        // [`crate::game::combat::attack::turn_toward::turn_to_point_way`]).
        let way = if ground {
            turn_toward::turn_to_point_way(goal, host.here())
        } else {
            turn_toward::turn_to_object_way(goal, host.here())
        };
        match turn_to_face(game, host, object, way, &mut self.turning) {
            crate::game::combat::attack::turn_toward::TurnRun::Disabled => {
                self.end(host, object, crate::game::combat::attack::turn_toward::TURN_DISABLED)
            }
            crate::game::combat::attack::turn_toward::TurnRun::Turning => Answer::GoingOn,
            crate::game::combat::attack::turn_toward::TurnRun::Done => Answer::Done,
        }
    }

    /// The use's pending step (sub-action 50, `CSSubActionHandler::UseAbilityPending` 0x007A83F0), its one run:
    /// COMMAND_PENDING on the caster's script, a refusal failing with its answer; allowed, the progress record cleared
    /// and the aim steps asked where the row's rules column 0xD97C90C5 has bit 0 and the target is seen
    /// (`QueueAimFireIfSeen` 0x007A4DD0, called at 0x007A876F). Done: the start's caller puts the conjure and the use
    /// behind it ([`super::UseAbility::queued_by_pending`]).
    pub(crate) fn pending_run(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> Answer {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        if self.aim(game.world).is_none() {
            return self.end(host, object, crate::game::combat::attack::TARGET_DESTROYED);
        }
        let mana = current_of(game.world, object, PROPERTY_MANA_STAMINA);
        // Sub-action 50's first step begins its progress before the handler runs (`Execute` 0x007A7300), refused or
        // not.
        sub_action_begin(game.world, object, SUBACTION_PENDING, 0);
        let pending =
            crate::game::combat::ability::ability_pending(game, object, ability, target, self.item, self.vector);
        if let Err(status) = pending {
            host.say(format!(
                "{now:.2} s: object {object}: COMMAND_PENDING refuses ability {ability}"
            ));
            return self.end(host, object, status);
        }
        host.say(format!(
            "{now:.2} s: object {object}: COMMAND_PENDING allows ability {ability} (mana {mana:?})"
        ));
        // `UseAbilityPending` (0x007A83F0) clears the creature's progress record once it has queued the conjure and the
        // use.
        sub_action_pending_done(game.world, object);
        // The use's step 8 carries flag 1 = !(column & 1): no instant impact for an aimed ability. With the bit set and
        // the target seen the aim steps are queued (the column test at 0x007A8752, `QueueAimFireIfSeen` at 0x007A876F).
        self.aim_fire = self.row.flags & 1 != 0
            && crate::game::combat::ability::queue_aim_fire_if_seen(game, object, self.target, self.vector);
        Answer::Done
    }
}
