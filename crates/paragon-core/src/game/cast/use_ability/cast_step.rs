use super::{CastPhase, Casting, Launched, PROPERTY_MANA_STAMINA, UseHost, current_of};
use crate::ai::movement;
use crate::game::Game;
use crate::game::carrier::Blend;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::{CAST_SECONDS, Impacts, cast_impacts, plan_aimed, sub_action_begin};
use crate::game::combat::attack::line_of_sight;
use crate::game::commands::{SUBACTION_ANIMATION, SUCCESSFUL};
use crate::game::performing::CASTS;
use crate::game::swing::{self, AIM, AIM_LOOP, FIRE, WITHDRAW};
use crate::world::World;
use crate::world::game::Data;

impl Casting {
    /// Every sub-action of the use done (the last, 8 or 37, has answered 1): the command stays current, finished, and
    /// ends in success at the creature's next step unless something clears it first (`World::complete`;
    /// [`CastPhase::Done`]); its body handed back now (its melee place is let go at the command's end), with `keep` the
    /// cast-end clip still to hand to the pause ([`UseHost::hand_back`]).
    fn finish(
        &mut self,
        world: &mut World,
        tables: &dyn Data,
        host: &mut dyn UseHost,
        object: u32,
        keep: Option<(f32, i32)>,
    ) {
        let current = world.orders(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if current == Some(self.command) {
            world.complete(tables, object, SUCCESSFUL);
        }
        self.phase = CastPhase::Done { keep };
        host.hand_back(true, keep);
    }

    /// `CSSubActionHandler::UseAbility` (0x007A7440): one run of the use, sub-action 8. Its first, ABILITY_CAST_START
    /// (its pieces: [`crate::game::combat::ability::cast_start`] and the event's
    /// [`crate::scripting::event_types::ability_cast_start::cast_start`]) and the cast clip or the direct impact
    /// ([`crate::scripting::event_types::ability_cast_impact::direct`]) ([`Self::cast`]); its later ones the stance's
    /// wait, the cast's impacts and end, or an aimed ability's shot. The projectile launched in the run, where one is.
    pub fn cast_run(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> (Answer, Option<Launched>) {
        self.each_run(game.world, game.tables, host, object);
        match self.phase {
            CastPhase::Stance { .. } | CastPhase::Cast { .. } | CastPhase::Aimed { .. } | CastPhase::Done { .. } => {
                self.cast_phase(game, host, object)
            }
            CastPhase::Approach | CastPhase::Conjure { .. } => self.cast(game, host, object),
        }
    }

    /// A later run of the use's cast, by its phase.
    fn cast_phase(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> (Answer, Option<Launched>) {
        let now = host.now();
        match self.phase.clone() {
            // Its sub-actions done, the command finished: nothing runs it again.
            CastPhase::Done { .. } | CastPhase::Approach | CastPhase::Conjure { .. } => (Answer::Done, None),
            CastPhase::Aimed {
                wait,
                mut loop_at,
                mut fire_at,
                mut withdraw_at,
                impact_at,
                mut impacted,
                until,
            } => {
                if now >= wait.0 && now < wait.1 {
                    let ray = line_of_sight::attack_sight_ray(game, object, self.target);
                    // One run of the aim's wait, sub-action 6 (`CSSubActionHandler::AimWait` 0x007A2410), its line of
                    // sight the level's ray (the call at 0x007A24CD; a point's, the call at 0x007A252D). Its vector 0 is
                    // the pending step's (`QueueAimFireIfSeen` 0x007A4DD0, CSSubActionHandler.cpp:1667-1680): the
                    // target's place as the start saw it, not the command's raw point.
                    let failure = swing::aim_wait_failure(
                        game.world,
                        object,
                        self.target,
                        Some(self.vector),
                        host.orientation(),
                        || host.shot_sight(ray, self.target),
                        |r| host.point_sight(r),
                    );
                    if let Some(status) = failure {
                        return (self.end(host, object, status), None);
                    }
                }
                for (at, row, repeat, blend) in [
                    (&mut loop_at, AIM_LOOP, true, Blend::Transition),
                    (&mut fire_at, FIRE, false, Blend::Usual),
                    (&mut withdraw_at, WITHDRAW, false, Blend::Transition),
                ] {
                    if at.is_some_and(|t| now >= t) {
                        *at = None;
                        if host.clip(row).is_some() {
                            host.play(row, repeat, blend);
                        }
                    }
                }
                let mut launched = None;
                if !impacted && now >= impact_at {
                    impacted = true;
                    launched = self.impact(game, host, object);
                }
                self.phase = CastPhase::Aimed {
                    wait,
                    loop_at,
                    fire_at,
                    withdraw_at,
                    impact_at,
                    impacted,
                    until,
                };
                if now >= until {
                    let tables = game.tables;
                    self.finish(game.world, tables, host, object, None);
                    return (Answer::Done, launched);
                }
                (Answer::GoingOn, launched)
            }
            CastPhase::Stance { until } => {
                if now < until {
                    return (Answer::GoingOn, None);
                }
                self.cast_clip(game, host, object, 0.0)
            }
            CastPhase::Cast {
                mut impacts,
                until,
                then,
            } => {
                let mut launched = None;
                let mut then = then;
                for _ in 0..impacts.due(now) {
                    launched = self.impact(game, host, object).or(launched);
                }
                self.phase = CastPhase::Cast { impacts, until, then };
                // The cast clip done, the clip that follows it plays: the animation set's Done (0x00696C50), asked of
                // the clip set when the cast clip began (`cast_clip`); here only that it has begun is noted.
                if let Some((at, row, length, false)) = then
                    && now >= at
                {
                    then = Some((at, row, length, true));
                    if let CastPhase::Cast { then: begun, .. } = &mut self.phase {
                        *begun = then;
                    }
                }
                if now >= until {
                    // The command is done a fifth of the cast and its end early; the end plays on and hands back to the
                    // pause when it is over (Done, 0x00696C50). It ends at the next step (`CastPhase::Done`).
                    let keep = match then {
                        Some((at, row, length, true)) => host.clip(row).map(|_| (at + length, row)),
                        _ => None,
                    };
                    let tables = game.tables;
                    self.finish(game.world, tables, host, object, keep);
                    return (Answer::Done, launched);
                }
                (Answer::GoingOn, launched)
            }
        }
    }

    /// Sub-action 8's first run: ABILITY_CAST_START, then the cast clip played (or none, the impact at once).
    pub fn cast(&mut self, game: &mut Game<'_>, host: &mut dyn UseHost, object: u32) -> (Answer, Option<Launched>) {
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
            return (self.end(host, object, status), None);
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
        if let Some(seconds) = stance {
            if self.row.cast_anim > 0 {
                self.phase = CastPhase::Stance { until: now + seconds };
                return (Answer::GoingOn, None);
            }
            return self.cast_clip(game, host, object, seconds);
        }
        self.cast_clip(game, host, object, 0.0)
    }

    /// The use past CAST_START and its stance: the cast clip played (or none, the impact at once where the step's flag
    /// 1 asks it), the command lasting at least `hold`, a stance clip's time.
    fn cast_clip(
        &mut self,
        game: &mut Game<'_>,
        host: &mut dyn UseHost,
        object: u32,
        hold: f32,
    ) -> (Answer, Option<Launched>) {
        let now = host.now();
        let ability = self.ability;
        // The stance's and the cast clip's sub-actions (37) begin here, as do the aim's.
        sub_action_begin(game.world, object, SUBACTION_ANIMATION, 0);
        // The aim steps the pending step queued (`QueueAimFireIfSeen` 0x007A4DD0) whatever clips the body has: an Aim,
        // a Fire it lacks plays nothing and raises no event.
        if self.aim_fire {
            let aim_length = host.clip(AIM).unwrap_or(0.0);
            return self.aimed(game, host, object, aim_length);
        }
        let cast_anim = self.row.cast_anim;
        if cast_anim == 0 {
            // No cast row (`UseAbility` 0x007A7440, CSSubActionHandler.cpp:2742-2777): no 37 is added; the impact is
            // raised at once from the cast record CAST_START's SetAbilityResult filled ([`Self::impact`]), only where
            // the step's flag 1 is set, `!(Flags & 1)` (`UseAbilityPending` 0x007A83F0, :2926-2946): an aimed ability
            // raises none here, seen or not. Never a projectile: only a clip's load event makes one (0x006B6F60), and
            // this use plays no clip.
            self.flight = None;
            let at = (self.row.flags & 1 == 0).then_some(now);
            self.phase = CastPhase::Cast {
                impacts: Impacts::at(at),
                until: now + hold,
                then: None,
            };
            // The impact and the last sub-action's answer come in this same frame, the end at the next step.
            return self.cast_phase(game, host, object);
        }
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
            let tables = game.tables;
            self.finish(game.world, tables, host, object, None);
            return (Answer::Done, None);
        }
        // A cast row the creature has no clip loaded for (a monster's own: the bear's Rage and Slam, 2023 and 2017) is
        // timed from the files, not by the hero's Arcane Bolt time: `own_cast_timing`.
        // Loaded on demand too (#304): the clip is then played, and still timed and struck from the files,
        // its command four fifths of its length and each of its event 7s an impact.
        let own = (!CASTS.contains(&cast_anim))
            .then(|| host.own_cast_timing(game.world, object, cast_anim))
            .flatten();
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
        // The projectile of a use that flies one is made at the clip's event 9 (`CCCreature::OnAnimEventProjectileLoad`
        // 0x006B6F60) and nowhere else: a clip with no event 9 makes none.
        self.load = self.flight.and(events[1]).map(|load| now + load);
        // The impacts at the clip's events alone ([`cast_impacts`]): each event 7, of the creature's own clip each in
        // its turn with its text (#304: Assault's four), beside a projectile-less load's; a projectile's launch.
        let (times, texts): (Vec<_>, Vec<_>) = own.into_iter().flat_map(|clip| clip.impacts).unzip();
        if !texts.is_empty()
            && let Some(orders) = game.world.orders_mut(object)
        {
            orders.cast_impact_texts = texts.into_iter();
        }
        let marks = (!times.is_empty()).then_some(&times[..]);
        let impacts = cast_impacts(marks, self.flight.is_some(), events, now);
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
        let command = host.cast_command_seconds(game.world, object, cast_anim);
        let then = match (clip, end) {
            (Some(length), Some(end_length)) => Some((now + length, end_row, end_length, false)),
            _ => None,
        };
        // The cast clip's TransitionTo, played when it is done (Done, 0x00696C50, at 3.0).
        if then.is_some() {
            host.then_once(end_row);
        }
        self.phase = CastPhase::Cast {
            impacts,
            until: now + command.max(hold),
            then,
        };
        self.cast_phase(game, host, object)
    }

    /// An aimed ability's shot ([`CastPhase::Aimed`]), its steps as a ranged attack's (`QueueAimFireIfSeen`
    /// 0x007A4DD0): Aim for the scripts' attack time where they set one, else at its own length
    /// ([`crate::game::swing::aim_step`]; the command's end zeroes that time, so a talent's plays at speed 1.0 unless
    /// its own scripts set one), the aim's loop for SetAimLoopDuration's seconds where the talent's scripts set one,
    /// Fire, its impact at Fire's ProjectileFire event (else half of it), then Withdraw.
    fn aimed(
        &mut self,
        game: &mut Game<'_>,
        host: &mut dyn UseHost,
        object: u32,
        aim_length: f32,
    ) -> (Answer, Option<Launched>) {
        let now = host.now();
        let combat = game.world.creature(object).map(|o| &o.combat);
        let wait = movement::ms_seconds(
            combat
                .map_or(0, crate::game::combat::combat_data::CombatData::aim_loop_ms)
                .max(0),
        );
        // The Aim step's float 3 (0x007A4E7C..0x007A4EA6) from the combat data's attack time, +0x64.
        let (aim_seconds, aim_speed) = swing::aim_step(
            aim_length,
            combat.map_or(0, crate::game::combat::combat_data::CombatData::attack_duration_ms),
        );
        let fire = host.clip(FIRE);
        let fire_length = fire.unwrap_or(0.0);
        let withdraw = host.clip(WITHDRAW).filter(|_| fire.is_some());
        let [_, fire_load, fire_launch] = host.cast_events(FIRE);
        let plan = plan_aimed(
            now,
            aim_seconds,
            wait,
            fire,
            withdraw,
            host.clip(AIM_LOOP).is_some(),
            fire_launch,
        );
        // The shot's projectile is made at Aim's ProjectileLoad (event 9), played at the Aim's speed, else at Fire's
        // (`swing::plan_shot`'s arrow, 0x006B6F60), else nowhere.
        let [_, aim_load, _] = host.cast_events(AIM);
        self.load = aim_load
            .map(|at| now + at / aim_speed)
            .or_else(|| fire_load.zip(plan.fire_at).map(|(at, fire)| fire + at));
        // Fire's launch launches only a projectile loaded (`RaiseProjectileLaunched` 0x006AFA40); with no load event, or
        // no launch event, the shot raises nothing.
        let impact_at = plan.impact_at.filter(|_| self.load.is_some());
        // The Aim's PlayAnimation (`QueueAimFireIfSeen` 0x007A4DD0, float 3 its speed): `Play(AIM, speed, 2.5, 1)`
        // (0x007A4390, the default blend).
        let blend = crate::game::commands::animation::Blend::DEFAULT.code();
        crate::animation::play::played(game.world, game.tables, object, AIM, aim_speed, blend, true);
        host.say(format!(
            "{now:.2} s: object {object} aims ability {}: aim {aim_seconds:.2} s, wait {wait:.2} s, fire {:.2} s",
            self.ability,
            fire_length + withdraw.unwrap_or(0.0)
        ));
        self.phase = CastPhase::Aimed {
            wait: plan.wait,
            loop_at: plan.loop_at,
            fire_at: plan.fire_at,
            withdraw_at: plan.withdraw_at,
            impact_at: impact_at.unwrap_or(plan.until),
            impacted: impact_at.is_none(),
            until: plan.until,
        };
        self.cast_phase(game, host, object)
    }
}
