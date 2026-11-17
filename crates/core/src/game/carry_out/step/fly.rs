//! `Commands::FlyStart`: sub-action 47.

use crate::ai::move_update::mover_of;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::game::carry_out::Fly;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;
use crate::game::sync::Placement;
use crate::math::Vec3;

/// A flight (`Commands::FlyStart` 0x00742C30: sub-action 47, commands.md). Its sub-action (`CSSubActionHandler::Fly` 0x007A2B60,
/// [`crate::game::carry_out::fly_at`]) fails a place further than 30 m on the ground, or one with no straight way where the command's flag 0 is
/// clear (-4); at the place and facing it it is done. Otherwise it switches the controller collision off at once where the
/// chosen clip has no event 0x23 (0x007A2F86) and adds sub-action 37 of the clip (0x007A3053), which the command then runs.
/// `Commands::FlyEnd` (0x00747330) switches the collision back on however the command ends (core's `command_completed`).
///
/// Sub-action 37 (`CSSubActionHandler::PlayAnimation` 0x007A4390) on its first run: the clip played at the commands' blend 2.5,
/// its int 7 unset. `ApplyAnimationPlacement` (0x007A3370) sets the root motion's target place (flag 1, vector 1) and target
/// yaw (flag 2, float 2), clears the movement controller's desired facing (`SetDesiredFacing` of the zero vector, CALL at
/// 0x007A33CB) and ends the ease at float 1 of the step, at least 101 ms ([`crate::game::sync::end_ms`]). The walk is dropped
/// (`CCCreature::DropWalk`), and the command lasts the step (`CCCreature::AnimationStepLength`, CALL 0x006957A0 at 0x007A4457):
/// its end is the sub-action's answer 1 ([`Carrying::until`]).
pub(super) fn begin_flight<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, command: &CommandData) {
    let (object, now) = (cx.object, cx.now);
    // 0x00742C60: a non-creature owner (slot 0x10's cast null) answers 0, adds no sub-action and is not moved.
    let is_creature =
        cx.f.world
            .get(object)
            .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature);
    let mut answer = SUCCESSFUL;
    if let (true, Some(l)) = (is_creature, command.location) {
        let mover = mover_of(cx.ctx.data, cx.f.world, object);
        // `CCCreature::PersonalSpace` (0x006A21A0, slot 0x9C), within which the turn clips by angle are asked.
        let personal_space = crate::game::combat::attack::reach::per_space(cx.f, object);
        // The grid `CanWalkStraight` looks up is the from location's area's (+0x20), and Fly gives both of its locations the
        // creature's own area (+0x254 read at 0x007A2D29, stored at 0x007A2D51 and 0x007A2D62), never the command location's:
        // the walk grid held, which is that area's.
        let grid = cx.grid.as_deref();
        let walks = |from: Vec3, to: Vec3| {
            // `CanWalkStraight` (0x00A46710) with flags 1 and 1 (PUSH 1, PUSH 1 at 0x007A2D40): the creature stamps and the
            // placeable counter not minded. With no grid held the walk test fails.
            WalkGrid::can_walk_straight(grid, from, to, mover, true, true)
        };
        let skip_walk_test = command.flags.first().copied().unwrap_or(false);
        let flight = crate::game::carry_out::fly_at(
            cx.f.world,
            object,
            &l,
            skip_walk_test,
            personal_space,
            &walks,
            &|row| host.has_clip(row),
            &|row| host.fly_clip(row),
        );
        match flight {
            Fly::Failed(code) => answer = code,
            Fly::Done => {}
            Fly::Play {
                clip,
                facing,
                fraction,
                no_collision,
            } => {
                if no_collision {
                    crate::ai::movement::disable_controller_collision(cx.f.world, object); // CALL at 0x007A2F86
                } else if let Some(events) = host.fly_clip(clip) {
                    host.controller_off_at(now + crate::ai::movement::ms_seconds(events.collision_ms));
                }
                let seconds = host.step_seconds(cx.f.world, object, clip);
                let placement = Placement {
                    position: Some(l.position),
                    facing: Some(facing),
                    percentage: fraction,
                };
                host.fly_played(clip, seconds, placement);
                let (c, w) = host.parts();
                w.desired_facing = Vec3::ZERO;
                w.drop_walk();
                c.until = Some(now + seconds.max(0.0));
                return;
            }
        }
    }
    cx.f.world.complete(object, answer);
}
