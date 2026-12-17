use super::{CastPhase, Casting, PROPERTY_MANA_STAMINA, UseHost, current_of};
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::game::Game;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::sub_action_begin;
use crate::game::commands::SUBACTION_ANIMATION;
use crate::game::performing::CASTS;

impl Casting {
    /// Finish only this step. RunCurrentCommand removes it and continues with any
    /// remaining entries, including a shot queued by UseAbilityPending.
    fn finish(&mut self, host: &mut dyn UseHost, end_row: Option<i32>) {
        self.phase = CastPhase::Done;
        host.hand_back(end_row);
    }

    /// `CSSubActionHandler::UseAbility` (0x007A7440): one run of the use, sub-action 8. Its first, ABILITY_CAST_START
    /// (its pieces: [`crate::game::combat::ability::cast_start`] and the event's
    /// [`crate::scripting::event_types::ability_cast_start::cast_start`]) and the cast clip or the direct impact
    /// ([`crate::scripting::event_types::ability_cast_impact::direct`]) ([`Self::cast`]); its later runs the cast clip,
    /// and end.
    pub fn cast_run(
        &mut self,
        game: &mut Game<'_>,
        host: &mut dyn UseHost,
        object: u32,
        spent_ms: i32,
        length_ms: &mut i32,
    ) -> Answer {
        match self.phase {
            CastPhase::Approach | CastPhase::Conjure => self.cast(game, host, object, length_ms),
            CastPhase::Stance => self.cast_clip(game, host, object, length_ms),
            _ => self.cast_phase(host, spent_ms >= *length_ms),
        }
    }

    /// A later run of the use's cast, by its phase.
    fn cast_phase(&mut self, host: &mut dyn UseHost, play_done: bool) -> Answer {
        let CastPhase::Cast { then } = self.phase else {
            return Answer::Done;
        };
        // PlayAnimation calls RemainingMs (0x007A464E) on the same record a save writes.
        if !play_done {
            return Answer::GoingOn;
        }
        self.finish(host, then);
        Answer::Done
    }

    /// Sub-action 8's first run: ABILITY_CAST_START, then the cast clip played (or none, the impact at once).
    pub fn cast(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32, length_ms: &mut i32) -> Answer {
        let now = host.now();
        let (ability, target) = (self.ability, self.target);
        let mana = current_of(game.world, object, PROPERTY_MANA_STAMINA);
        // Sub-action 8's checks before CAST_START (0x007A7440; DAOLib 5996ac5 dev/ABILITIES.md, "The instant impact
        // with CastAnim 0 and the other answers of sub-action 8"), `cast_start`'s: −8 for a disabling effect, then −1
        // for a `Range` 0 ability at another creature out of striking reach (the ring is not asked again).
        if let Err(status) = crate::game::combat::ability::cast_start(game, object, ability, target, self.item) {
            host.say(format!(
                "{now:.2} s: object {object}'s ability {ability} fails before ABILITY_CAST_START ({status})"
            ));
            return self.end(host, object, status);
        }
        let after = current_of(game.world, object, PROPERTY_MANA_STAMINA);
        host.say(format!(
            "{now:.2} s: object {object}: ABILITY_CAST_START {ability} on ability_core (mana {mana:?} -> {after:?})"
        ));
        // After CAST_START, the use's own stance (0x007A763B): its clip goes before the cast clip, sub-action 37; with
        // no cast clip the impact does not wait for it (0x007A7440 queues it there and then), the command does.
        let stance = self
            .stance
            .and_then(|drawn| host.full_stance(game.world, object, drawn));
        *length_ms = (stance.unwrap_or_default() * MS_PER_SECOND).round() as i32;
        if stance.is_some() && self.row.cast_anim > 0 {
            self.phase = CastPhase::Stance;
            return Answer::GoingOn;
        }
        self.cast_clip(game, host, object, length_ms)
    }

    /// The use past CAST_START and its stance: the cast clip played (or none, the impact at once where the step's flag
    /// 1 asks it). A direct impact leaves any draw timer in place.
    fn cast_clip(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32, length_ms: &mut i32) -> Answer {
        let now = host.now();
        let ability = self.ability;
        let cast_anim = self.row.cast_anim;
        if cast_anim == 0 {
            // No cast row (`UseAbility` 0x007A7440, CSSubActionHandler.cpp:2742-2777): no 37 is added; the impact is
            // raised at once from the cast record CAST_START's SetAbilityResult filled, only where
            // the step's flag 1 is set, `!(Flags & 1)` (`UseAbilityPending` 0x007A83F0, :2926-2946): an aimed ability
            // raises none here, seen or not. Never a projectile: only a clip's load event makes one (0x006B6F60), and
            // this use plays no clip.
            if self.row.flags & 1 == 0 {
                let target = self.target;
                let health = current_of(game.world, target, crate::game::combat::HEALTH);
                crate::game::combat::ability::cast_impact(game, object);
                host.say(format!(
                    "{now:.2} s: object {object}: ABILITY_CAST_IMPACT {ability} at {target} (health {health:?})"
                ));
            }
            self.phase = CastPhase::Cast { then: None };
            // The impact and the last sub-action's answer come in this same frame, the end at the next step.
            return self.cast_phase(host, *length_ms <= 0);
        }
        sub_action_begin(game.world, object, SUBACTION_ANIMATION, 0);
        // PlayAnimation cancels the approach stop on its first run (0x007A4636).
        // Otherwise the stop clip can take the main slot back from this cast.
        host.drop_walk();
        let clip = host.clip(cast_anim);
        // The impact comes from the cast animation's own events (0x007A7440, DAOLib dev/ABILITIES.md): a body whose
        // animation set has no such clip plays nothing, so the use ends at once with the cost paid and no impact,
        // no projectile and no cooldown (Eluvian: Arcane Bolt as a mouse or a stone golem). Other rows
        // load on demand and use the actor's step length below.
        if clip.is_none() && host.plays_clips() && CASTS.contains(&cast_anim) {
            host.say(format!(
                "{now:.2} s: object {object} has no cast clip (row {cast_anim}) for ability {ability}: no impact"
            ));
            // Sub-action 8 has returned 1: the use ends at the next step (`CastPhase::Done`).
            self.finish(host, None);
            return Answer::Done;
        }
        // Use the actor's step length for both preloaded and on-demand clips (#304).
        // Only the playing clip can deliver hits, including a mark at time zero.
        let command = host.cast_command_seconds(game.world, object, cast_anim);
        *length_ms = (command * MS_PER_SECOND).round() as i32;
        if clip.is_some() {
            host.play(cast_anim);
            // UseAbility's PlayAnimation (0x007A45AA) has no speed override.
            crate::animation::play::begin_root_motion(game.world, game.tables, object, cast_anim, 1.0);
        }
        host.say(format!(
            "{now:.2} s: object {object} casts ability {ability} for {command:.2} s"
        ));
        // The clip that follows the cast clip, a clip that does not loop: its row's TransitionTo
        // (`AnimBase::SetNextAnimationIfNotLooping` 0x00A5F480 through `GdaTables::GetAnimTransitionTo` 0x005CA6B0),
        // played when the cast clip is done (`CCObject::OnAnimEventAnimationDone` 0x00696C50): cast-end 290 and 291
        // after the direct and the area cast in the shipped table.
        let end_row = crate::game::performing::row_transition(game.tables, cast_anim);
        // The command lasts sub-action 37's time, four fifths of the cast's step length over the creature's own trees,
        // a missing node counting -1 s (`cast_command_seconds`); the arcane horror's Cast Area has no Cast Area end, so
        // its area casts end at 1.01 s, not at its 2.27 s clip's end (#213; DAOLib 26f1d38). A time of 0 or less leaves
        // no time (0x007A1AE0, signed), so sub-action 37 reaches its phase switch in the run that played the clip:
        // `SubAction::RemainingMs` (0x007A1AE0, called at 0x007A464E) answers 0 for a duration of 0 or less, and with
        // its phase 0 and no TransitionTo asked the step answers 1 (0x007A4390). The cast then ends at its next step,
        // and the end resets the cast record (`Commands::EndShared` 0x00746900, `CastRecord::Reset` at 0x00746ABF), so
        // an impact not yet due finds the record's ability 0 and raises nothing (`RaiseAbilityImpact` 0x006AF488).
        // Whatever the creature has loaded: the use adds sub-action 37 with flag 3 for any cast row but 0 (0x007A781A),
        // and its time is the row's step length's.
        let then = (clip.is_some() && end_row > 0 && host.clip(end_row).is_some()).then_some(end_row);
        if let Some(row) = then {
            host.then_once(row);
        }
        self.phase = CastPhase::Cast { then };
        self.cast_phase(host, *length_ms <= 0)
    }
}
