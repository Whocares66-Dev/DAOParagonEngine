//! A walk through several places (sub-action 52, `CSSubActionHandler::MoveToMultiLocations` 0x007A9BD0).
//!
//! For the game: a script's CommandMoveToMultiLocations walks a creature through its places in turn, the way to the
//! next searched ahead, its own script told at each place but the last (EVENT_TYPE_REACHED_WAYPOINT), the first again
//! after the last where the walk loops.
//!
//! What this holds: [`PointsWalk`], the walk's data and its controller path slots ([`Points`]) and its standing count.
//!
//! What happens, in order: the start ([`move_to_points_start`]) puts the walk on the list; its first run makes each
//! place its approach goal from where the creature stands and runs the walk; each later run is the move update's walk
//! part (the move target, the step of a creature not drawn, who is in the way, a conversation's space kept) then one
//! run of the walk ([`crate::ai::multi_move`]), the events it raised run at once on the creature's script. The walk's
//! answer 1 (the last place passed) is the step done; any other but 0 its failure, whose end drops the walk.
//!
//! In the exe: `Commands::MoveToPointsStart` 0x007457C0, `MoveToMultiLocations` 0x007A9BD0 over the move update
//! 0x007A9130.

use crate::ai::drive;
use crate::ai::multi_move::MultiMoveWalker;
use crate::ai::multi_move::Points;
use crate::ai::multi_move::deliver_reached;
use crate::ai::multi_move::first_goals;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::move_to_location::walk_part;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::combat::melee_ring::Stall;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::Subaction;
use crate::world::World;

/// The index of the saved walk's weapon-state mode (int 2); its place is int 5
/// ([`crate::ai::multi_move::FIRST_PLACE_INT`]): a load walks on from the place it was walking to (DAOLib dev/SAVES.md:
/// 52 resumes at its saved int 5).
const MODE_INT: usize = 2;

/// Sub-action 52's data: the walk through the places and the controller's path slots ([`Points`]), and its standing
/// count (int 1 and vector 2 of its move update, [`Stall`]).
#[derive(Clone, Debug)]
pub struct PointsWalk {
    pub points: Points,
    pub stall: Stall,
    /// Its first run made: the move update's walk part runs from the second on.
    pub begun: bool,
}

impl PointsWalk {
    /// The walk through `points`, its first run not yet made.
    fn new(points: Points) -> Self {
        Self {
            points,
            stall: Stall::default(),
            begun: false,
        }
    }
}

impl PointsWalk {
    /// The walk as a save writes it (`SubAction::Write` 0x00743C70, [`crate::ai::multi_move::MultiMove::saved`]): the
    /// command's data with int 2 the mode and ints 5 and 6 the places walked to and searched to; flag 0 written
    /// cleared, so a load makes the route again from where the creature stands.
    pub(in crate::game::carry_out) fn saved(&self, command: &CommandData) -> Subaction {
        self.points.walk.saved(command, self.points.mode)
    }

    /// The walk a save's record holds: the command's walk from the place it was walking to (its int 5), with the mode
    /// it was started with (int 2, kept as saved: a load does not call the start again, DAOLib dev/SAVES.md, "The
    /// command's start handler is not called"). None for a command with no place.
    pub(in crate::game::carry_out) fn read(command: &CommandData, record: &Subaction) -> Option<Self> {
        let mut from = command.clone();
        let place = record
            .data
            .ints()
            .get(crate::ai::multi_move::FIRST_PLACE_INT)
            .copied()
            .unwrap_or(0)
            .max(0);
        crate::game::commands::put(&mut from.ints, crate::ai::multi_move::FIRST_PLACE_INT, 0, place);
        let mode = record.data.ints().get(MODE_INT).copied().unwrap_or(0);
        Points::of(&from, mode).map(Self::new)
    }
}

/// `Commands::MoveToPointsStart` (0x007457C0) for a creature: the walk through the command's places (sub-action 52),
/// int 2 the weapon-state mode (`GetMovementMode` 0x00745250); nothing for a command with no place, which then ends
/// with success.
pub(in crate::game::carry_out) fn move_to_points_start(
    world: &World,
    object: u32,
    command: &CommandData,
) -> Vec<Entry> {
    let mode = drive::creature_movement_mode(world, object);
    Points::of(command, mode)
        .map(|points| Entry::giving_way(SubAction::MoveToMultiLocations(Box::new(PointsWalk::new(points)))))
        .into_iter()
        .collect()
}

/// One run of the walk through places: its first run walks at once; a later one runs the move update's walk part first
/// (its in-the-way pass meeting the controlled creature or not). Its answer 1 is done, its creature going idle; 0 goes
/// on; any other fails the command.
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut PointsWalk) -> Answer {
    let (object, now) = (cx.object, cx.now);
    let met = std::mem::replace(&mut walk.begun, true) && walk_part(cx, host);
    let answer = walk_points(cx, host, walk, met);
    if answer == 0 {
        return Answer::GoingOn;
    }
    host.say(format!(
        "{now:.2} s: object {object} ends its walk through places: {answer}"
    ));
    if answer == SUCCESSFUL {
        // The movement controller goes idle (`EnterIdle` 0x00A6ABF0: the pause over the movement tree, 0x00A6AC81).
        if host.parts().1.anim.held().is_none() {
            host.enter_idle(cx.game.world);
        }
        return Answer::Done;
    }
    // Its end drops the walk with no stop clip (`Commands::MoveToPointsEnd` 0x00746DC0 → `CCCreature::DropWalk`
    // 0x006A2A20); the pause plays, as a move's failed end has it.
    host.controller_mut().drop_walk();
    host.play_pause(cx.game.world);
    Answer::Failed(answer)
}

/// One run of the walk (0x007A9BD0, once an update, [`crate::ai::multi_move`]): the sub-action's answer, 0 going on, 1
/// done (the last place passed), or a failure (-4, -8, -9). `met` is the in-the-way pass's meeting the controlled
/// creature this update. The walker's path goes into the controller's current slot for the run and is taken back after;
/// the events it raises run on the creature's script at once (`RunEventScript`, 0x007A9BD0), after the update's walk,
/// before the next update.
fn walk_points<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, walk: &mut PointsWalk, met: bool) -> i32 {
    let object = cx.object;
    let here = host.here();
    let PointsWalk { points, stall, .. } = walk;
    // The first run (flag 0 clear) makes each place its approach goal (`PlainApproachGoal` 0x007A31C0 with floats 1 and
    // 0, [`first_goals`]), from where the creature stands.
    let goals = (!points.walk.begun).then(|| {
        first_goals(
            cx.game.world,
            cx.game.tables,
            &cx.ctx,
            object,
            here.xy(),
            &points.walk.places,
            points.range,
        )
    });
    let Points { walk, slots, .. } = points;
    let blocked = host.parts().0.blocked;
    let w = host.controller_mut();
    {
        let slot = slots.current();
        slot.path = std::mem::take(&mut w.path);
        slot.next = w.next;
        slot.search = w.search.take();
        slot.blocked = blocked;
    }
    let mut mover = MultiMoveWalker {
        game: &mut *cx.game,
        ctx: cx.ctx,
        object,
        here,
        walker: &mut *w,
        stall,
        slots: &mut *slots,
        ms: cx.update_ms,
        met,
        reached: Vec::new(),
    };
    if let Some(goals) = goals {
        let mut goals = goals.into_iter();
        walk.first_run(&mut mover, |p| goals.next().unwrap_or(p));
    }
    let answer = walk.run(&mut mover);
    let reached = std::mem::take(&mut mover.reached);
    let slot = slots.current();
    w.path = std::mem::take(&mut slot.path);
    w.next = slot.next;
    w.search = slot.search.take();
    if blocked != slot.blocked {
        host.carrying_mut().blocked = slot.blocked;
    }
    deliver_reached(reached, object, |event| {
        crate::scripting::delivery::run_event_script(cx.game, object, event);
    });
    answer
}
