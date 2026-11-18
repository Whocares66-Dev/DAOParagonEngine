//! A flight as a step of its command (sub-action 47, `CSSubActionHandler::Fly` 0x007A2B60).
//!
//! For the game: a creature carried by one clip to a place nearby (a dragon's or a high dragon's landing, a creature
//! thrown up a ledge), the clip chosen by the distance and the turn. The command's start (`Commands::FlyStart`
//! 0x00742C30) puts this one step on the list. Its run ([`run`]) fails a place further than 30 m on the ground, or one
//! with no straight way where the command's flag 0 is clear (-4), and is done where the creature is at the place and
//! facing it; else it switches the controller's collision off at once where the chosen clip has no event 0x23 (else
//! at that event, 0x007A2F86), adds the clip's play behind it (sub-action 37 with byte 1, at 0x007A3053:
//! [`super::play_animation`], placed at the place with the facing) and is done, so the play runs in the same step.
//! `Commands::FlyEnd` (0x00747330) switches the collision back on however the command ends (core's `command_completed`).

use crate::ai::move_update::mover_of;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::carry_out::Fly;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::play_animation::{PlayAddedBy, PlayAnimationStep};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::commands::animation::PlayingAnimation;
use crate::game::sync::Placement;
use crate::math::Vec3;

/// One run of the flight on its command's data.
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>) -> Answer {
    let (object, now) = (cx.object, cx.now);
    let Some(l) =
        cx.f.game
            .world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .and_then(|c| c.location)
    else {
        return Answer::Done;
    };
    let skip_walk_test =
        cx.f.game
            .world
            .get(object)
            .and_then(|o| o.current.as_ref())
            .and_then(|c| c.flags.first().copied())
            .unwrap_or(false);
    let mover = mover_of(cx.ctx.data, cx.f.game.world, object);
    // `CCCreature::PersonalSpace` (0x006A21A0, slot 0x9C), within which the turn clips by angle are asked.
    let personal_space = crate::game::combat::attack::reach::per_space(cx.f.game.world, cx.f.game.tables(), object);
    // The grid `CanWalkStraight` looks up is the from location's area's (+0x20), and Fly gives both of its locations the
    // creature's own area (+0x254 read at 0x007A2D29, stored at 0x007A2D51 and 0x007A2D62), never the command location's:
    // the grid of that area.
    let grid = cx.f.game.world.walk_grid_of(object);
    let walks = |from: Vec3, to: Vec3| {
        // `CanWalkStraight` (0x00A46710) with flags 1 and 1 (PUSH 1, PUSH 1 at 0x007A2D40): the creature stamps and the
        // placeable counter not minded. In an area with no grid the walk test fails.
        WalkGrid::can_walk_straight(grid, from, to, mover, true, true)
    };
    let flight = crate::game::carry_out::fly_at(
        cx.f.game.world,
        object,
        &l,
        skip_walk_test,
        personal_space,
        &walks,
        &|row| host.has_clip(row),
        &|row| host.fly_clip(row),
    );
    match flight {
        Fly::Failed(code) => Answer::Failed(code),
        Fly::Done => Answer::Done,
        Fly::Play {
            clip,
            facing,
            fraction,
            no_collision,
        } => {
            if no_collision {
                crate::ai::movement::disable_controller_collision(cx.f.game.world, object); // CALL at 0x007A2F86
            } else if let Some(events) = host.fly_clip(clip) {
                host.controller_off_at(now + crate::ai::movement::ms_seconds(events.collision_ms));
            }
            // The play's data (0x007A2F9D..0x007A3043): the clip, its placement at the place with the facing over the
            // share `fraction` (flags 1 and 2, vector 1, float 2, float 1); no next clip, no flag 5.
            let placement = Placement {
                position: Some(l.position),
                facing: Some(facing),
                percentage: fraction,
            };
            let play = PlayingAnimation::added_by_start(clip, Some(placement), false);
            if let Some(o) = cx.f.game.world.get_mut(object) {
                o.sub_actions.push(Entry::new(
                    SubAction::PlayAnimation(Box::new(PlayAnimationStep::new(play, PlayAddedBy::Flight))),
                    true,
                ));
            }
            Answer::Done
        }
    }
}
