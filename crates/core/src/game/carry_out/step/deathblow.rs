//! A deathblow command's start: the killing move a fighter makes on a foe the scripts have doomed.
//!
//! The scripts queue the command on the attacker once a blow's result is a deathblow. Its start decides everything in
//! one go: the target dies now, by a death effect whose creator is the attacker, and the attacker plays the blow's cast
//! clip, bound to its victim, while the game's time is the attacker's to slow and, at a large creature, the camera
//! follows it. The command then lasts as long as the cast.
//!
//! In order ([`begin_deathblow`]):
//! 1. the two figures are read from the body: what the blow's choice asks that the world does not hold;
//! 2. the start runs ([`deathblow_start`]): an attacker that is no combat humanoid starts nothing; else its movement is
//!    stopped dead, the row, the placement and the victim are chosen, the victim is killed, lent trees are applied and
//!    the pair is bound;
//! 3. a start that added no cast (no humanoid, a refused weapon, a row with no cast animation) leaves a command with
//!    nothing to do, which ends with success at the attacker's next step;
//! 4. else the attacker turns to its victim, the body makes the cast's clips ready, and the cast's play is put on the
//!    command's list ([`PlayingAnimation::added_by_start`], byte 0, so a soft clear ends the blow), which the runner
//!    runs in the same step (`super::play_animation`): placed against the victim, its movement controller out of the
//!    others' way until the clip's time is out;
//! 5. the attacker takes hold of the time scale and, with a placement, of the camera's follow ([`World::deathblow_begun`]).
//!
//! Stands for `Commands::DeathblowStart` (0x00745E10) as the command's start handler, which reads the attacker's body
//! and so runs in the creature's step ([`super::step_commands`]) as the command is started. The end is
//! `Commands::DeathblowEnd` (0x00747360), run by the command's end whatever ends it (`World::deathblow_end`).
//!
//! [`World::deathblow_begun`]: crate::world::World::deathblow_begun

use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::play_animation::{PlayAddedBy, PlayAnimationStep};
use crate::game::carry_out::sub_actions::{Entry, SubAction};
use crate::game::combat::deathblow::DeathblowHost;
use crate::game::combat::deathblow::DeathblowStarted;
use crate::game::combat::deathblow::deathblow_start;
use crate::game::commands::CommandData;
use crate::game::commands::START_REFUSED_END;
use crate::game::commands::animation::PlayingAnimation;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;

/// The piercing type a bare model's main hand is taken to have: a blade's (table 102's PiercingType 1), with the style
/// its figure was built in ([`DeathblowFigures::built_wield`]).
const BARE_MODEL_PIERCING: i32 = 1;

/// What a deathblow's start reads of the attacker's and the target's figures: what the body knows and the world may
/// not hold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeathblowFigures {
    /// The gore option (`Stub::GetByte_0xC` of the client options +0x88, read at 0x00745FBF).
    pub gore: bool,
    /// How the attacker wields as its model was built (table 102's WeaponWield: 1 one weapon, 2 two, 3 two-handed):
    /// the style of a bare model, a creature with nothing equipped in the world.
    pub built_wield: i32,
    /// The apr_base rows of the attacker's and the target's figures, for a creature whose world appearance is 0.
    pub attacker_look: Option<i32>,
    pub target_look: Option<i32>,
    /// The animation the target is playing (`CCObject::GetPlayingAnimation` 0x006956B0).
    pub target_playing: Option<i32>,
}

/// A deathblow command's start (`Commands::DeathblowStart` 0x00745E10): the victim killed and the cast begun, or a
/// command with nothing to do.
pub(super) fn begin_deathblow<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (attacker, now) = (cx.object, cx.now);
    let target = command.objects.first().copied().unwrap_or(OBJECT_INVALID);
    let script_type = command.ints.first().copied().unwrap_or(0);
    let figures = host.deathblow_figures(target);
    let bare_model = cx.f.world.get(attacker).is_some_and(|o| o.equipped.is_empty());
    let started = deathblow_start(
        cx.f,
        attacker,
        target,
        script_type,
        DeathblowHost {
            gore: figures.gore,
            standin: bare_model.then_some((BARE_MODEL_PIERCING, figures.built_wield)),
            attacker_look: figures.attacker_look,
            target_look: figures.target_look,
            target_playing: figures.target_playing,
            rand: &mut || host.random(),
        },
    );
    let (choice, cast, placed) = match started {
        DeathblowStarted::NotHumanoid => {
            host.info(&format!(
                "{now:.2} s: object {attacker}'s deathblow on {target} starts nothing: the attacker is no combat humanoid"
            ));
            cx.f.world.complete(attacker, START_REFUSED_END);
            return;
        }
        DeathblowStarted::Refused(choice) => {
            host.info(&format!(
                "{now:.2} s: object {attacker}'s deathblow on {target} is refused ({})",
                choice.why
            ));
            stop_dead(host);
            cx.f.world.complete(attacker, START_REFUSED_END);
            return;
        }
        DeathblowStarted::Begun { choice, cast, placed } => (choice, cast, placed),
    };
    stop_dead(host);
    host.info(&format!(
        "{now:.2} s: object {attacker} deathblows {target}: row {}, placement {}, cast {cast}, victim {:?} ({})",
        choice.row, choice.placement, choice.victim, choice.why
    ));
    // `AddPlayAnimationSubAction` (0x007A5FC0) adds nothing for the animation 0 and answers 0: none of the start's tail
    // runs (0x00746406), and the command has no sub-action.
    if cast == 0 {
        cx.f.world.complete(attacker, START_REFUSED_END);
        return;
    }
    if let Some(victim) = choice.victim {
        // The victim's ring places are let go with it. No call of the exe stands behind this: its rings are the
        // creature's own and die with its model, where here they are kept by target in the world.
        cx.f.world.melee.release(victim, None);
        face(cx, host, victim);
    }
    host.fetch_clips(cast);
    host.parts().0.attack = None;
    // `AddPlayAnimationSubAction(cast, 0, 0, 1, -1, placement)` at 0x007463EF: the play at the list's back with byte 0
    // (`AddSubAction(0x25, .., 0, 0, 0)` at 0x007A5FC0), which the runner runs in this step.
    let play = PlayingAnimation::added_by_start(cast, placed, true);
    if let Some(o) = cx.f.world.get_mut(attacker) {
        o.sub_actions.push(Entry::giving_way(SubAction::PlayAnimation(Box::new(
            PlayAnimationStep::new(play, PlayAddedBy::Deathblow),
        ))));
    }
    cx.f.world.deathblow_begun(attacker, choice.placement);
}

/// `MovementController::SetState(0)` at the start's head (0x00745EC4), for every attacker that is a combat humanoid:
/// the walk dropped, the controller idle with its speed zeroed, no stop clip asked.
fn stop_dead<N>(host: &mut dyn CommandHost<N>) {
    host.parts().1.drop_walk();
}

/// The attacker turned to its victim where it stands, before its cast plays.
fn face<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, victim: u32) {
    let Some(to) = cx.f.world.get(victim).map(|o| o.position) else {
        return;
    };
    let from = host.here();
    let toward = Vec3::new(to.x - from.x, to.y - from.y, 0.0);
    host.parts().1.orientation = Vec3::from_angle(toward.to_angle());
}

#[cfg(test)]
mod tests {
    use crate::ai::movement::INTERACTION_COUNT;
    use crate::game::commands::animation::Blend;
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    use crate::game::commands::{DEATHBLOW, SUCCESSFUL};
    use crate::game::performing::DEATHBLOW_DEFAULT_CAST;
    use crate::math::Vec3;
    use crate::scripting::commands::names::COMMAND_DEATH_BLOW;
    use crate::scripting::value::Value::{Int as I, Object as O};
    use crate::test_support::{ANY, TableRows};

    /// The animation table's number among the m2da tables.
    const ANIMATIONS: i32 = crate::game::commands::animation::TABLE_ANIMATIONS;
    /// The cast clip's seconds, and its row's step length where the clip runs on into another.
    const CAST_SECONDS: f32 = 1.0;
    const CAST_STEP_SECONDS: f32 = 1.5;
    /// How far along +x the victim stands.
    const AWAY: f32 = 1.5;
    /// The death effect's type (`CGameEffect::CGameEffect(effect, 7)` in `Commands::DeathblowStart` 0x00745E10).
    const EFFECT_DEATH: i32 = 7;
    /// The most frames a test waits for the command's end.
    const MOST_FRAMES: usize = 100;

    /// A stage with an attacker and a target `AWAY` from it along +x. `humanoid`: every appearance has the combat
    /// humanoid's tree. The attacker's body was built with one weapon and has the default cast's clip.
    fn stage(humanoid: bool) -> (Stage, u32, u32) {
        let mut table = TableRows::default().text(ANIMATIONS, "AnimName", DEATHBLOW_DEFAULT_CAST, "cast");
        if humanoid {
            table = table.text(crate::TABLE_APPEARANCE, "CombatModelTree", ANY, "combat_humanoid");
        }
        let table: &'static TableRows = Box::leak(Box::new(table));
        let mut s = Stage::new();
        s.data = Some(table);
        let attacker = s.creature(Vec3::ZERO);
        let target = s.creature(Vec3::X * AWAY);
        for c in [attacker, target] {
            s.w.get_mut(c).unwrap().appearance = 1;
        }
        let body = s.bodies.get_mut(&attacker).unwrap();
        body.figures.built_wield = 1;
        body.clips.insert(DEATHBLOW_DEFAULT_CAST, CAST_SECONDS);
        body.step_lengths.insert(DEATHBLOW_DEFAULT_CAST, CAST_STEP_SECONDS);
        (s, attacker, target)
    }

    /// `AddCommand(attacker, CommandDeathBlow(target, 0))`: the engine chooses the row.
    fn deathblow(s: &mut Stage, attacker: u32, target: u32) {
        let command = s.cmd(attacker, COMMAND_DEATH_BLOW, &[O(target), I(0)]).remove(0);
        s.give(attacker, &command);
    }

    fn killed_by(s: &Stage, target: u32, attacker: u32) -> bool {
        let effects = &s.w.get(target).unwrap().effects;
        effects.iter().any(|e| e.kind == EFFECT_DEATH && e.creator == attacker)
    }

    fn interaction_count(s: &Stage, c: u32) -> Option<i32> {
        s.w.get(c).unwrap().state.get(INTERACTION_COUNT).copied()
    }

    /// Frames until the attacker has no command under way.
    fn until_ended(s: &mut Stage, attacker: u32) {
        for _ in 0..MOST_FRAMES {
            if s.current(attacker) == 0 {
                return;
            }
            s.frame(FRAME_MS);
        }
        panic!("the deathblow never ended");
    }

    /// The start kills and casts in the step that starts the command (0x00745E10: the death effect added at 0x00746234,
    /// the cast's sub-action at 0x00746401, which the same step runs): the target holds the attacker's death effect,
    /// and the attacker, turned to its victim, plays the cast once at the commands' blend.
    #[test]
    fn the_start_kills_the_target_and_plays_the_cast_in_one_step() {
        let (mut s, a, t) = stage(true);
        deathblow(&mut s, a, t);
        s.frame(FRAME_MS);
        assert_eq!(s.current(a), DEATHBLOW);
        assert!(killed_by(&s, t, a));
        let body = &s.bodies[&a];
        assert_eq!(body.played, [(DEATHBLOW_DEFAULT_CAST, Blend::DEFAULT, false)]);
        let facing = body.controller.orientation;
        assert!(
            facing.x > 0.99 && facing.y.abs() < 1e-3,
            "turned to the victim: {facing:?}"
        );
    }

    /// The cast is a play with no next clip, so its sub-action lasts the row's `AnimationStepLength`
    /// (`CSSubActionHandler::PlayAnimation` 0x007A4390, the length at 0x007A444E), the clip and what it runs on into,
    /// not the clip alone: the command lasts that long, to two steps, and ends with success.
    #[test]
    fn the_command_lasts_the_casts_step_length_and_ends_with_success() {
        let (mut s, a, t) = stage(true);
        deathblow(&mut s, a, t);
        s.frame(FRAME_MS);
        let began = s.now;
        until_ended(&mut s, a);
        let time = s.now - began;
        let two_steps = 2.0 * FRAME_MS / 1000.0;
        assert!(
            (CAST_STEP_SECONDS..=CAST_STEP_SECONDS + two_steps).contains(&time),
            "{time}"
        );
        assert_eq!(s.completes(a), [(DEATHBLOW, SUCCESSFUL)]);
    }

    /// The cast is added with its flag 5 (`push 1` at 0x007463E7) and no int 6: the attacker's controller interaction
    /// count goes down by one at the cast's first run (0x007A462F) and up by one once the clip's time is out
    /// (0x007A467E), so no other creature's sweep meets the attacker while the cast plays.
    #[test]
    fn the_cast_takes_its_attacker_out_of_the_others_way_while_it_plays() {
        /// A count above the one a creature starts with, so that "down by one" and "set to one" differ.
        const COUNT: i32 = 2;
        let (mut s, a, t) = stage(true);
        s.w.get_mut(a).unwrap().state.insert(INTERACTION_COUNT, COUNT);
        deathblow(&mut s, a, t);
        s.frame(FRAME_MS);
        assert_eq!(interaction_count(&s, a), Some(COUNT - 1));
        while !s.w.finished(a) {
            assert_eq!(interaction_count(&s, a), Some(COUNT - 1), "while the cast plays");
            s.frame(FRAME_MS);
        }
        assert_eq!(s.current(a), DEATHBLOW, "the command is still the one under way");
        assert_eq!(
            interaction_count(&s, a),
            Some(COUNT),
            "given back when the clip's time is out"
        );
    }

    /// A clear while the cast plays ends the command through `Commands::DeathblowEnd` (0x00747360), which sets the
    /// count to exactly 1 (`SetControllerInteractionCount` 0x0069EBB0 at 0x007473E7): the attacker is met again though
    /// the clip was cut short, and its next step does nothing more for the blow.
    #[test]
    fn a_clear_while_the_cast_plays_puts_the_attacker_back_in_the_others_way() {
        let (mut s, a, t) = stage(true);
        deathblow(&mut s, a, t);
        s.frame(FRAME_MS);
        assert!(interaction_count(&s, a).is_some_and(|count| count <= 0));
        s.clear(a, true);
        assert_eq!(s.current(a), 0);
        assert_eq!(interaction_count(&s, a), Some(1));
        s.frame(FRAME_MS);
        assert_eq!(interaction_count(&s, a), Some(1));
        assert!(!s.w.get(a).unwrap().sub_actions.plays_animation(), "the cast is let go");
    }

    /// The cast's play is added with byte 0 (`AddSubAction(0x25, .., 0, 0, 0)` in `AddPlayAnimationSubAction` 0x007A5FC0,
    /// called at 0x007463EF): a soft clear (`ClearCurrentCommand` 0x0073C730 reads the front's byte) ends the blow while its
    /// cast plays, the count put back by its end.
    #[test]
    fn a_soft_clear_ends_the_blow_while_its_cast_plays() {
        let (mut s, a, t) = stage(true);
        deathblow(&mut s, a, t);
        s.frame(FRAME_MS);
        assert!(s.w.get(a).unwrap().sub_actions.plays_animation(), "the cast plays");
        s.clear(a, false);
        assert_eq!(s.current(a), 0);
        assert_eq!(interaction_count(&s, a), Some(1));
    }

    /// An attacker that is no combat humanoid starts nothing (`ForScript_IsHumanoid` 0x006A25A0, `JZ` at 0x00745EB6):
    /// nobody dies, nothing is played, and the command, with no sub-action, ends with success at the next step.
    #[test]
    fn an_attacker_that_is_no_combat_humanoid_kills_nobody_and_its_command_ends_with_success() {
        let (mut s, a, t) = stage(false);
        deathblow(&mut s, a, t);
        s.frame(FRAME_MS);
        assert_eq!(s.current(a), DEATHBLOW);
        s.frame(FRAME_MS);
        assert_eq!(s.current(a), 0);
        assert!(!killed_by(&s, t, a));
        assert!(s.bodies[&a].played.is_empty());
        assert_eq!(s.completes(a), [(DEATHBLOW, SUCCESSFUL)]);
    }
}
