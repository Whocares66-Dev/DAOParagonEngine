use super::{CastPhase, Casting, PROPERTY_MANA_STAMINA, UseHost, current_of};
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::game::Game;
use crate::game::carrier::Blend;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::{CAST_SECONDS, Impacts, cast_impacts, sub_action_begin};
use crate::game::commands::SUBACTION_ANIMATION;
use crate::game::performing::CASTS;

impl Casting {
    /// Finish only this step. RunCurrentCommand removes it and continues with any
    /// remaining entries, including a shot queued by UseAbilityPending.
    fn finish(&mut self, host: &mut dyn UseHost, keep: Option<(f32, i32)>) {
        self.phase = CastPhase::Done { keep };
        host.hand_back(keep);
    }

    /// `CSSubActionHandler::UseAbility` (0x007A7440): one run of the use, sub-action 8. Its first, ABILITY_CAST_START
    /// (its pieces: [`crate::game::combat::ability::cast_start`] and the event's
    /// [`crate::scripting::event_types::ability_cast_start::cast_start`]) and the cast clip or the direct impact
    /// ([`crate::scripting::event_types::ability_cast_impact::direct`]) ([`Self::cast`]); its later runs the cast clip,
    /// impacts and end.
    pub fn cast_run(
        &mut self,
        game: &mut Game<'_>,
        host: &mut dyn UseHost,
        object: u32,
        spent_ms: i32,
        length_ms: &mut i32,
    ) -> Answer {
        self.wait_for_scene(crate::world::objects::scene::away(game.world, object));
        match self.phase {
            CastPhase::Approach | CastPhase::Conjure { .. } => self.cast(game, host, object, length_ms),
            CastPhase::Stance => self.cast_clip(game, host, object, length_ms),
            _ => self.cast_phase(game, host, object, spent_ms >= *length_ms),
        }
    }

    /// A later run of the use's cast, by its phase.
    fn cast_phase(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32, play_done: bool) -> Answer {
        let now = host.now();
        let CastPhase::Cast {
            ref mut impacts,
            ref mut then,
        } = self.phase
        else {
            return Answer::Done;
        };
        let due = impacts.due(now);
        // The animation set plays the transition when its first clip ends (Done, 0x00696C50).
        if let Some((at, _, _, begun)) = then {
            *begun |= now >= *at;
        }
        let then = *then;
        for _ in 0..due {
            self.impact(game, host, object);
        }
        // PlayAnimation calls RemainingMs (0x007A464E) on the same record a save writes.
        if !play_done {
            return Answer::GoingOn;
        }
        // A cast can finish while the transition is still playing.
        let keep = match then {
            Some((at, row, length, true)) => host.clip(row).map(|_| (at + length, row)),
            _ => None,
        };
        self.finish(host, keep);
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
            // raised at once from the cast record CAST_START's SetAbilityResult filled ([`Self::impact`]), only where
            // the step's flag 1 is set, `!(Flags & 1)` (`UseAbilityPending` 0x007A83F0, :2926-2946): an aimed ability
            // raises none here, seen or not. Never a projectile: only a clip's load event makes one (0x006B6F60), and
            // this use plays no clip.
            let at = (self.row.flags & 1 == 0).then_some(now);
            self.phase = CastPhase::Cast {
                impacts: Impacts::at(at),
                then: None,
            };
            // The impact and the last sub-action's answer come in this same frame, the end at the next step.
            return self.cast_phase(game, host, object, *length_ms <= 0);
        }
        sub_action_begin(game.world, object, SUBACTION_ANIMATION, 0);
        let clip = host.clip(cast_anim);
        // The impact comes from the cast animation's own events (0x007A7440, DAOLib dev/ABILITIES.md): a body whose
        // animation set has no such clip plays nothing, so the use ends at once with the cost paid and no impact,
        // no projectile and no cooldown (Eluvian: Arcane Bolt as a mouse or a stone golem). Only the rows a creature
        // is given clips for (`CASTS`): any other row's clip is not loaded, and its cast is timed from the files.
        if clip.is_none() && host.plays_clips() && CASTS.contains(&cast_anim) {
            host.say(format!(
                "{now:.2} s: object {object} has no cast clip (row {cast_anim}) for ability {ability}: no impact"
            ));
            // Sub-action 8 has returned 1: the use ends at the next step (`CastPhase::Done`).
            self.finish(host, None);
            return Answer::Done;
        }
        // A cast row the creature has no clip loaded for (a monster's own: the bear's Rage and Slam, 2023 and 2017) is
        // timed from the files, not by the hero's Arcane Bolt time: `own_cast_timing`.
        // Loaded on demand too (#304): the clip is then played, and still timed and struck from the files,
        // its command four fifths of its length and each of its event 7s an impact.
        let own = (!CASTS.contains(&cast_anim))
            .then(|| host.own_cast_timing(game.world, object, cast_anim))
            .flatten();
        let command = own.as_ref().map_or_else(
            || host.cast_command_seconds(game.world, object, cast_anim),
            |own| own.command,
        );
        *length_ms = (command * MS_PER_SECOND).round() as i32;
        let seconds = match clip {
            Some(length) => {
                host.play(cast_anim, false, Blend::Usual);
                own.as_ref().map_or(length, |own| own.command)
            }
            None => own.as_ref().map_or(CAST_SECONDS, |own| own.command),
        };
        host.say(format!(
            "{now:.2} s: object {object} casts ability {ability} for {seconds:.2} s"
        ));
        // The clip that follows the cast clip, a clip that does not loop: its row's TransitionTo
        // (`AnimBase::SetNextAnimationIfNotLooping` 0x00A5F480 through `GdaTables::GetAnimTransitionTo` 0x005CA6B0),
        // played when the cast clip is done (`CCObject::OnAnimEventAnimationDone` 0x00696C50): cast-end 290 and 291
        // after the direct and the area cast in the shipped table.
        let end_row = crate::game::performing::row_transition(game.tables, cast_anim);
        let end = (end_row > 0).then(|| host.clip(end_row)).flatten();
        let events = own
            .as_ref()
            .map_or_else(|| host.cast_events(cast_anim), |own| own.events);
        // Event 7 carries per-hit text (#304, Assault). Projectile marks are dispatched by the playing clip.
        let (times, texts): (Vec<_>, Vec<_>) = own.into_iter().flat_map(|clip| clip.impacts).unzip();
        if !texts.is_empty()
            && let Some(orders) = game.world.orders_mut(object)
        {
            orders.cast_impact_texts = texts.into_iter();
        }
        let marks = (!times.is_empty()).then_some(&times[..]);
        let impacts = cast_impacts(marks, events[0], now);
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
        let then = match (clip, end) {
            (Some(length), Some(end_length)) => Some((now + length, end_row, end_length, false)),
            _ => None,
        };
        // The cast clip's TransitionTo, played when it is done (Done, 0x00696C50, at 3.0).
        if then.is_some() {
            host.then_once(end_row);
        }
        self.phase = CastPhase::Cast { impacts, then };
        self.cast_phase(game, host, object, *length_ms <= 0)
    }
}
