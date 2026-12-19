use super::{CastPhase, Casting, PROPERTY_MANA_STAMINA, UseHost, current_of};
use crate::ai::ai_slice::MS_PER_SECOND;
use crate::game::Game;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::sub_action_begin;
use crate::game::commands::SUBACTION_ANIMATION;
use crate::game::commands::animation::Blend;

impl Casting {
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
            CastPhase::Cast => self.cast_phase(spent_ms >= *length_ms),
            CastPhase::Done => Answer::Done,
        }
    }

    /// PlayAnimation calls RemainingMs (0x007A464E) on the same record a save writes.
    /// Finishing this step leaves the clip and its successor to AnimationDone.
    fn cast_phase(&mut self, done: bool) -> Answer {
        if done {
            self.phase = CastPhase::Done;
            Answer::Done
        } else {
            self.phase = CastPhase::Cast;
            Answer::GoingOn
        }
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
            // The impact and the last sub-action's answer come in this same frame, the end at the next step.
            return self.cast_phase(*length_ms <= 0);
        }
        sub_action_begin(game.world, object, SUBACTION_ANIMATION, 0);
        // PlayAnimation cancels the approach stop on its first run (0x007A4636).
        // Otherwise the stop clip can take the main slot back from this cast.
        host.drop_walk();
        // The impact comes from the cast animation's own events (0x007A7440, DAOLib dev/ABILITIES.md). The use adds
        // sub-action 37 for any cast row but 0 (0x007A781A) and asks nothing of what the creature has loaded: the step
        // length is the row's over the creature's own trees (#304), and the play is made whatever that length is
        // (`PlayAnimation` 0x007A4390: `AnimationStepLength`, then `owner->Play`), so a clip no earlier play has loaded
        // is loaded by this one and its marks are raised from it. A body whose trees have no node for the row has a
        // step of -1 s: `Play` shows nothing (or the row's Replacement, `CCObject::Play` 0x0069B3D0) and the use ends
        // below in this run with the cost paid and no impact, no projectile and no cooldown (Eluvian: Arcane Bolt as a
        // mouse or a stone golem).
        let command = host.cast_command_seconds(game.world, object, cast_anim);
        *length_ms = (command * MS_PER_SECOND).round() as i32;
        // PlayAnimation (0x007A45AA) follows any pause AttackEnd issued in this frame.
        // Play starts root motion and records TransitionTo on the same body.
        crate::animation::play::played(
            game.world,
            game.tables,
            object,
            cast_anim,
            1.0,
            Blend::DEFAULT.code(),
            true,
        );
        host.say(format!(
            "{now:.2} s: object {object} casts ability {ability} for {command:.2} s"
        ));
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
        self.cast_phase(*length_ms <= 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::play::Played;
    use crate::game::carrier::recorded::Recorded;
    use crate::game::cast::MISSING_NODE_MS;
    use crate::game::combat::ability::{AbilityRow, UseMoves};
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// Fixture: a talent's cast row, one no figure loads when it is built (`performing::CASTS` has the spells' and the
    /// shots' rows alone).
    const TALENT_CAST_ROW: i32 = 2017;
    /// Fixture: the row's step length over the caster's trees, and the same less its truncated fifth (0x007A44AE).
    const STEP_MS: i32 = 1267;
    const COMMAND_MS: i32 = 1014;

    /// A caster in an area and its use past CAST_START and its stance, its cast row `TALENT_CAST_ROW`.
    fn use_at_its_cast_clip(world: &mut World) -> (u32, Casting) {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let caster = world.add(ObjectType::Creature, "caster", "", area, Vec3::ZERO);
        let state = Casting {
            command: 0,
            ability: 1,
            target: caster,
            point: Vec3::ZERO,
            vector: Vec3::ZERO,
            item: OBJECT_INVALID,
            row: AbilityRow {
                cast_anim: TALENT_CAST_ROW,
                ..AbilityRow::default()
            },
            reach: None,
            melee: false,
            moves: UseMoves {
                approach: false,
                turn: false,
            },
            conjure: 0.0,
            conjure_effect: 0,
            conjure_speed: 1.0,
            stance: None,
            turning: false,
            aim_fire: false,
            timeout: None,
            phase: CastPhase::Stance,
        };
        (caster, state)
    }

    /// The rows core played on `object`, in order.
    fn rows_played(world: &World, object: u32) -> Vec<i32> {
        world
            .told_iter::<Played>()
            .filter(|p| p.object == object)
            .map(|p| p.row)
            .collect()
    }

    /// When a use reaches its cast clip, the use-ability command shall immediately play the cast row and time it by the
    /// row's step length, whether or not the body has the row's clip loaded. [UseAbility 0x007A7440: sub-action 37
    /// added for any row but 0 at 0x007A781A; PlayAnimation 0x007A4390: `owner->Play` after `AnimationStepLength`]
    #[test]
    fn a_cast_row_is_played_whether_or_not_its_clip_is_loaded() {
        for loaded in [true, false] {
            let mut world = World::default();
            let (caster, mut state) = use_at_its_cast_clip(&mut world);
            let mut host = Recorded {
                clips: loaded.then_some((TALENT_CAST_ROW, 5.0)).into_iter().collect(),
                step_ms: STEP_MS,
                ..Recorded::default()
            };
            let mut length_ms = 0;
            let answer = {
                let mut f = crate::scripting::delivery::functions(&mut world);
                state.cast_run(&mut f.game, &mut host, caster, 0, &mut length_ms)
            };
            assert_eq!(answer, Answer::GoingOn, "loaded {loaded}");
            assert!(matches!(state.phase, CastPhase::Cast), "loaded {loaded}");
            assert_eq!(length_ms, COMMAND_MS, "loaded {loaded}");
            assert_eq!(rows_played(&world, caster), [TALENT_CAST_ROW], "loaded {loaded}");
            assert!(host.asked.contains(&"drop_walk"), "loaded {loaded}");
        }
    }

    /// If the caster's trees have no node for the cast row, then the use-ability command shall still hand the row to
    /// the play call and end the use's step in that run. [PlayAnimation 0x007A4390: the play is not tested on the
    /// length; RemainingMs 0x007A1AE0 answers 0 for a duration of 0 or less]
    #[test]
    fn a_cast_row_the_trees_lack_is_handed_to_the_play_and_ends_at_once() {
        let mut world = World::default();
        let (caster, mut state) = use_at_its_cast_clip(&mut world);
        let mut host = Recorded {
            step_ms: MISSING_NODE_MS,
            ..Recorded::default()
        };
        let mut length_ms = 0;
        let answer = {
            let mut f = crate::scripting::delivery::functions(&mut world);
            state.cast_run(&mut f.game, &mut host, caster, 0, &mut length_ms)
        };
        assert_eq!(answer, Answer::Done);
        assert!(matches!(state.phase, CastPhase::Done));
        assert!(length_ms <= 0);
        // With no host to say the body lacks the row, the play call takes it as had (`played`).
        assert_eq!(rows_played(&world, caster), [TALENT_CAST_ROW]);
    }
}
