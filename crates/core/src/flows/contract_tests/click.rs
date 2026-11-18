//! The flow of a move click: the order given, the path found, the walk, the arrival and its event.

use super::*;
use crate::game::commands::{PLAYER_COMMAND_ADDED, SUCCESSFUL};
use crate::gui::explore_actions::ORDER_RECEIVED;
use crate::test_support::trace::Trace;

/// The point clicked: 4 m along +x from [`START`], on the open ground.
const POINT: Vec3 = Vec3::new(14.0, 10.0, 0.0);

/// The events of the flow, on the hero's script.
const EVENTS: [(Who, i32); 3] = [
    (Who::Hero, PLAYER_COMMAND_ADDED),
    (Who::Hero, ORDER_RECEIVED),
    (Who::Hero, COMMAND_COMPLETE),
];
/// The facts of the flow.
const FACTS: [Fact; 4] = [Fact::MoveUnderWay, Fact::PathWalked, Fact::LeftStart, Fact::Arrived];

/// When the player clicks a move on open ground, the game shall in this order: PLAYER_COMMAND_ADDED, ORDER_RECEIVED,
/// the move under way, its path walked, the hero away, its arrival within 0.5 m, COMMAND_COMPLETE with success.
/// [party: a_move_click_moves_then_tells_the_order, a_group_move_sends_the_controlled_creature_to_the_point
/// (MoveCharacterToLocationMessage 0x0070C9A0, MoveToPoint 0x00764020, MoveGroupTo 0x006389F0, MoveToLocation
/// 0x006ADF70, OrderReceived 0x007F6370); commands: a_players_command_runs_player_command_added_before_its_clear
/// (QueueCommand 0x0073CD10 at 0x0073CDD1), a_walker_not_drawn_is_carried_to_its_place_by_its_moves_own_runs
/// (MoveToLocationStart 0x00745661, MoveUpdate 0x007A9130), a_walk_that_arrives_ends_with_success_at_the_next_step
/// (WithinBand 0x007A964C, StepCommands 0x0073D320), a_steps_end_runs_command_complete_inside_the_step
/// (SendCommandComplete 0x00743DD0, RunEventScript at 0x00743EFA)]
#[test]
fn a_click_walks_the_hero_to_the_point_and_tells_its_arrival() {
    let mut scene = scene(Role::Walker);
    let trace = Trace::run(
        &mut scene,
        |s| s.look(&EVENTS, &FACTS),
        |s| s.click(POINT),
        MOST_FRAMES,
        Scene::frame,
    );
    let added = Seen::Heard(Who::Hero, PLAYER_COMMAND_ADDED);
    let told = Seen::Heard(Who::Hero, ORDER_RECEIVED);
    let arrived = Seen::Is(Fact::Arrived);
    let complete = Seen::Heard(Who::Hero, COMMAND_COMPLETE);
    trace.in_order(&[
        added,
        told,
        Seen::Is(Fact::MoveUnderWay),
        Seen::Is(Fact::PathWalked),
        Seen::Is(Fact::LeftStart),
        arrived,
        complete,
    ]);
    // Each step's own timing, as its area states it: the two events inside the click, the move begun at the hero's
    // next step, its COMMAND_COMPLETE at the step after the one it arrived in.
    trace.happened_immediately(&added);
    trace.happened_immediately(&told);
    trace.at_next_update(&Seen::Is(Fact::MoveUnderWay));
    trace.at_update_after(&arrived, &complete);
    assert_eq!(trace.count(&added), 1, "one order");
    assert_eq!(trace.count(&complete), 1, "one end");
    assert_eq!(
        (scene.completed_with(Who::Hero), scene.previous(Who::Hero)),
        (SUCCESSFUL, MOVE_TO_LOCATION),
        "the move's success"
    );
}
