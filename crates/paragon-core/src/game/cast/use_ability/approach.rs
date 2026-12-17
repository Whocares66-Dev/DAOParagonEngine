use super::{CastPhase, Casting, PROPERTY_MANA_STAMINA, UseHost, current_of};
use crate::game::Game;
use crate::game::approach::approach_timeout;
use crate::game::carrier::turn_to_face;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::sub_action_pending_done;
use crate::game::combat::ability;
use crate::game::combat::attack::{reach, turn_toward};
use crate::game::commands::{CommandData, SUCCESSFUL, USE_ABILITY};
use crate::game::effects::{animation, engine_adds};
use crate::math::Vec3;
use crate::world::World;
use crate::world::objects::scene;

impl Casting {
    /// The use begun: the checks, then its state; or the command ended at once.
    pub fn begin(game: &mut Game<'_>, host: &mut dyn UseHost, object: u32, command: &CommandData) -> Option<Self> {
        let now = host.now();
        let ability = command.int(0);
        // An object 0 no object answers is a use on the ground at the command's vector 0 (`use_target`).
        let target = ability::use_target(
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
        let given = command.object(1);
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
            let (mut row, item) = ability::check_use_why(game, object, ability, tag, given)?;
            // An archer's shot (Flags bit 0) flies the weapon's projectile, any other its own (0x006B71B8).
            row.projectile = reach::ability_projectile(game, object, &row);
            // The engine's target test (0x00742E00), for every use (0x00744191-0x007441D4): a neutral target is no
            // hostile ability's, and no target only a ground ability's; the command ends at once with no mana spent.
            if !ability::target_valid(game.world, object, target, row.target_type) {
                return Err((-1, "the target is not valid for the ability's target type".to_owned()));
            }
            Ok((row, item))
        })();
        let (row, item) = match checked {
            Ok(checked) => checked,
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
        let tables = game.tables;
        let reach = if target == object {
            None
        } else if row.range == 0 && game.world.get(target).is_some() {
            Some(reach::reach(game.world, tables, object, target))
        } else if row.range == 0 && target == crate::scripting::value::OBJECT_INVALID && command.location.is_some() {
            // A Range 0 use at a ground point: sub-action 14 with floats 0 and 1 left 0, so it walks to within 0.05
            // m of the point (0x00743F50, 0x007A99B0; DAOLib dev/ABILITIES.md, "The ground target" [C]).
            Some(0.0)
        } else {
            Some(row.reach(tables).unwrap_or(ability::MAX_RANGE))
        };
        let loops = row.conjure_loops(tables);
        let loop_anim = row.conjure_loop_anim(tables);
        let flight = ability::Flight::read(tables, row.projectile);
        let stance = ability::ability_stance(game.world, tables, object, ability);
        // The conjure's loop clip counts only where it loops on the caster (`IsAnimationLooping`, 0x0074462A).
        let looping = loop_anim.is_some_and(|r| animation::animation_loops(game.world, tables, object, r));
        let moves = ability::use_moves(game.world, tables, object, target);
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
            let seconds = ability::conjure_seconds(start, looped, loops, command_time);
            let speed = ability::conjure_speed(start, looped, seconds);
            let ms = ability::conjure_effect_ms(seconds, speed);
            let effect = engine_adds::add_conjure_effect(game, object, row.conjure_vfx, ability, ms);
            (seconds, effect, speed)
        } else {
            // No ConjureAnim: the builder's conjure block is skipped whole, whatever the command's time.
            (0.0, 0, 1.0)
        };
        // `UseAbilityStart` (0x00743F50): the target there (its +0x120), else the command's own vector 0.
        let vector = game
            .world
            .object(target)
            .and(game.world.place(target))
            .map_or(point, |o| o.position);
        Some(Self {
            command: command.id,
            ability,
            target,
            point,
            seen: vector,
            vector,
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
            turning: false,
            aim_fire: false,
            timeout: approach_timeout(command),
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
        self.seen = there;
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
