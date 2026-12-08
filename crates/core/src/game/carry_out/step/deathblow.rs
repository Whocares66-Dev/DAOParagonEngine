//! A deathblow command's start: the killing move a fighter makes on a foe the scripts have doomed.
//!
//! The scripts queue the command on the attacker once a blow's result is a deathblow. Its start decides everything in
//! one go: the target dies now, by a death effect whose creator is the attacker, and the attacker plays the blow's cast
//! clip, bound to its victim, while the game's time is the attacker's to slow and, at a large creature, the camera
//! follows it. The command then lasts as long as the cast.
//!
//! In order ([`begin_deathblow`]):
//! 1. the two figures are read from the body: what the blow's choice asks that the world does not hold;
//! 2. the start runs ([`deathblow_start`](crate::game::combat::deathblow::deathblow_start)): an attacker that is no
//!    combat humanoid starts nothing; else its movement is stopped dead, the row, the placement and the victim are
//!    chosen, the victim is killed, lent trees are applied and the pair is bound;
//! 3. a start that added no cast (no humanoid, a refused weapon, a row with no cast animation) leaves a command with
//!    nothing to do, which ends with success at the attacker's next step;
//! 4. else the body makes the cast's clips ready, and the cast's play is put on the command's list
//!    ([`PlayingAnimation::added_by_start`], byte 0, so a soft clear ends the blow), which the runner runs in the same
//!    step (`super::play_animation`): placed against the victim, its movement controller out of the others' way until
//!    the clip's time is out. The start turns nothing itself (0x00745E10 writes no orientation): the attacker comes to
//!    face its victim by the cast's placement (`ComputeClipPlacement` 0x007A5A30 gives the yaw toward the victim, or
//!    the table row's), which the clip's root motion carries out over the placement's share of the clip
//!    (`ApplyAnimationPlacement` 0x007A3370, `RootMotion::Update` 0x00A65ED0), and only for a clip with a gob track or
//!    a root motion made to run without one (`RootMotion::Start` 0x00A65BD0, the test at 0x00A65ED0's head);
//! 5. the attacker takes hold of the time scale and, with a placement, of the camera's follow
//!    ([`World::deathblow_begun`]).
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
use crate::game::combat::deathblow;
use crate::game::combat::deathblow::DeathblowHost;
use crate::game::combat::deathblow::DeathblowStarted;
use crate::game::commands::CommandData;
use crate::game::commands::START_REFUSED_END;
use crate::game::commands::animation::PlayingAnimation;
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
    let figures = host.deathblow_figures(cx.game.world, target);
    let bare_model = cx.game.world.holdings(attacker).is_some_and(|o| o.equipped.is_empty());
    let standin = bare_model.then_some((BARE_MODEL_PIERCING, figures.built_wield));
    // The selection's callback runs while core borrows the game. Find out whether it needs a draw
    // before borrowing the host's generator from that same world.
    let mut needs_random = false;
    let look = cx
        .game
        .world
        .model_state(attacker)
        .map(|o| o.appearance)
        .filter(|&look| look != 0)
        .or(figures.attacker_look);
    if script_type == 0
        && crate::game::combat::is_creature(cx.game.world, attacker)
        && crate::game::combat::attack::deathblow_start::combat_humanoid_look(cx.game.tables(), look.unwrap_or(0))
    {
        crate::game::combat::attack::deathblow_start::deathblow_choice(
            cx.game,
            attacker,
            target,
            script_type,
            figures.gore,
            standin,
            figures.target_look,
            figures.target_playing,
            &mut || {
                needs_random = true;
                0
            },
        );
    }
    let random = if needs_random { host.random(cx.game.world) } else { 0 };
    let started = deathblow::deathblow_start(
        cx.game,
        attacker,
        target,
        script_type,
        DeathblowHost {
            gore: figures.gore,
            standin,
            attacker_look: figures.attacker_look,
            target_look: figures.target_look,
            target_playing: figures.target_playing,
            rand: &mut || random,
        },
    );
    let (choice, cast, placed) = match started {
        DeathblowStarted::NotHumanoid => {
            host.info(&format!(
                "{now:.2} s: object {attacker}'s deathblow on {target} starts nothing: the attacker is no combat humanoid"
            ));
            let tables = cx.game.tables();
            cx.game.world.complete(tables, attacker, START_REFUSED_END);
            return;
        }
        DeathblowStarted::Refused(choice) => {
            host.info(&format!(
                "{now:.2} s: object {attacker}'s deathblow on {target} is refused ({})",
                choice.why
            ));
            stop_dead(host);
            let tables = cx.game.tables();
            cx.game.world.complete(tables, attacker, START_REFUSED_END);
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
        let tables = cx.game.tables();
        cx.game.world.complete(tables, attacker, START_REFUSED_END);
        return;
    }
    host.fetch_clips(cx.game.world, cast);
    // `AddPlayAnimationSubAction(cast, 0, 0, 1, -1, placement)` at 0x007463EF: the play at the list's back with byte 0
    // (`AddSubAction(0x25, .., 0, 0, 0)` at 0x007A5FC0), which the runner runs in this step.
    let play = PlayingAnimation::added_by_start(cast, placed, true);
    if let Some(o) = cx.game.world.orders_mut(attacker) {
        o.sub_actions.push(Entry::giving_way(SubAction::PlayAnimation(Box::new(
            PlayAnimationStep::new(play, PlayAddedBy::Deathblow),
        ))));
    }
    cx.game.world.deathblow_begun(attacker, choice.placement);
}

/// `MovementController::SetState(0)` at the start's head (0x00745EC4), for every attacker that is a combat humanoid:
/// the walk dropped, the controller idle with its speed zeroed, no stop clip asked.
fn stop_dead<N>(host: &mut dyn CommandHost<N>) {
    host.controller_mut().drop_walk();
}
