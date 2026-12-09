use super::{CastPhase, Casting, UseHost};
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::game::Game;
use crate::game::carrier::Blend;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::{conjure_loop_from, sub_action_begin, sub_action_end};
use crate::game::commands::SUBACTION_CONJURE;
use crate::game::effects::engine_adds;
use crate::world::World;
use crate::world::game::Data;

/// A use that ended other than in success (`Commands::UseAbilityEnd` 0x00746BA0, past its status test at 0x00746BE6):
/// the creature and the ability (the command's int 0), told ([`World::tell`]) for [`take_failed_uses`], which takes the
/// ability's conjure visual off the creature (`RemoveMatchingEffects` by the ability and its `ConjureVFX`, 0x00746C29):
/// the world cannot name the visual without the ability's row. A use that ends in success keeps it to the end of its
/// own time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, bevy_ecs::message::Message)]
pub struct FailedUse {
    pub creature: u32,
    pub ability: i32,
}

/// The conjure effects of the uses that ended other than in success ([`FailedUse`], taken in the order told): the
/// ability's `ConjureVFX` (`CRules::GetInt` with the column hash 0x2B6BDC9F) taken off the creature where it names one
/// (0x00746C29), each going to its cessation at once. A use that ends in success keeps its effect until the effect's
/// own time is out ([`crate::game::effects::engine_adds::add_conjure_effect`]'s duration).
pub fn take_failed_uses(game: &mut Game<'_>) {
    for FailedUse {
        creature: object,
        ability,
    } in game.world.take_told::<FailedUse>()
    {
        let row = crate::game::combat::ability::AbilityRow::read(game.tables(), ability).map_or(0, |r| r.conjure_vfx);
        if row != 0 {
            engine_adds::remove_visual_effects(game, object, row, ability);
        }
    }
}
impl Casting {
    /// One run of the conjure (sub-action 7, `CSSubActionHandler::Conjure` 0x007A66A0). Its first
    /// (`conjure_first_run`): -8 for a disabling effect; with a ConjureAnim its held visual effect started, the
    /// caster's walk dropped, the ConjureAnim played at the step's speed for a conjure of some time and the conjure's
    /// own draw or sheathe over it; a conjure of no time is done at once (int 5 of 0, 0x007A6709). Its later ones ask
    /// the disabling flags again (0x007A66DA), hand the conjure's start clip to its loop clip at its time, store the
    /// step's progress and are done once its time is out. The step's length, milliseconds, is written for a save
    /// (`SubAction` +0x14).
    pub(crate) fn conjure_run(
        &mut self,
        world: &mut World,
        tables: &dyn Data,
        host: &mut dyn UseHost,
        object: u32,
        length_ms: &mut i32,
    ) -> Answer {
        let now = host.now();
        self.each_run(world, host, object);
        let CastPhase::Conjure { from, until, loop_from } = self.phase else {
            return self.conjure_first_run(world, tables, host, object, length_ms);
        };
        // Every run of the conjure asks the disabling flags again (0x007A66DA).
        if crate::game::combat::ability::conjure_disabled(world, tables, object, self.row.ability_type) {
            return self.end(host, object, crate::game::combat::ability::DISABLED);
        }
        if let Some((at, row)) = loop_from
            && now >= at
        {
            if host.clip(row).is_some() {
                host.play(row, true, Blend::Transition);
            }
            self.phase = CastPhase::Conjure {
                from,
                until,
                loop_from: None,
            };
        }
        // The conjure's step stores its progress (`CSSubActionHandler::Execute` 0x007A7300 -> `StoreProgress`): its
        // time over its length going on, full when it answers done.
        let length = ((until - from) * MS_PER_SECOND).round() as i32;
        if world.effect_clock().is_conjure_held(object) {
            if world.effect_clock_mut().take_conjure_release(object) {
                sub_action_end(world, object, SUBACTION_CONJURE, length, length, 1);
                return Answer::Done;
            }
            let spent = (((now - from) * MS_PER_SECOND).round() as i32).clamp(0, (length - 1).max(0));
            sub_action_end(world, object, SUBACTION_CONJURE, spent, length, 0);
            return Answer::GoingOn;
        }
        // The elapsed ms, never past the length: the record's +0xC (`SubAction::Read` 0x00744FC0).
        let spent = (((now - from) * MS_PER_SECOND).round() as i32).min(length);
        let result = i32::from(now >= until);
        sub_action_end(world, object, SUBACTION_CONJURE, spent, length, result);
        if now < until {
            return Answer::GoingOn;
        }
        Answer::Done
    }

    /// The conjure's first run ([`Self::conjure_run`]).
    fn conjure_first_run(
        &mut self,
        world: &mut World,
        tables: &dyn Data,
        host: &mut dyn UseHost,
        object: u32,
        length_ms: &mut i32,
    ) -> Answer {
        let now = host.now();
        let ability = self.ability;
        let (ability_type, conjure_anim, effect) = (self.row.ability_type, self.row.conjure_anim, self.conjure_effect);
        let first =
            crate::game::combat::ability::conjure_first_run(world, tables, object, ability_type, conjure_anim, effect);
        let conjures = match first {
            Err(status) => return self.end(host, object, status),
            Ok(conjures) => conjures,
        };
        let start = host.clip(self.row.conjure_anim);
        let looped = self.loop_anim.and_then(|r| host.clip(r));
        // A use with no ConjureAnim has no conjure, whatever its time (int 5 is 0: done at 0x007A6709).
        let seconds = if conjures { self.conjure } else { 0.0 };
        if conjures {
            host.drop_walk();
            // The ConjureAnim at the step's float 0, its speed, for a conjure of some time (int 4 above 0, 0x007A673B;
            // the float at 0x007A6742, the call at 0x007A676C).
            if seconds > 0.0 && start.is_some() {
                host.play_at_speed(self.row.conjure_anim, self.conjure_speed);
            }
            // Then the conjure's own draw or sheathe over its clip, also with no clip for a conjure time of 0
            // (`SetWeaponState(creature, int 6, 1)`, 0x007A6780).
            if let Some(drawn) = self.stance {
                host.overlay_stance(world, object, drawn);
            }
        }
        if seconds <= 0.0 {
            return Answer::Done;
        }
        let loop_from = self
            .loop_anim
            .and_then(|row| conjure_loop_from(now, seconds, start, looped.is_some()).map(|at| (at, row)));
        host.say(format!(
            "{now:.2} s: object {object} conjures ability {ability} for {seconds:.2} s"
        ));
        // The sub-action record's length is in ms (+0x14, field 0x4160, `SubAction::Read` 0x00744FC0).
        let length = (seconds * MS_PER_SECOND).round() as i32;
        *length_ms = length;
        sub_action_begin(world, object, SUBACTION_CONJURE, 0);
        sub_action_end(world, object, SUBACTION_CONJURE, 0, length, 0);
        self.phase = CastPhase::Conjure {
            from: now,
            until: now + seconds,
            loop_from,
        };
        Answer::GoingOn
    }
}
