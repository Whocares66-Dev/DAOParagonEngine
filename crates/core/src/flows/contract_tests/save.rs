//! The flow of a fight saved and loaded: what the loaded game holds and does at its first frames, as the save had it.

use super::*;
use crate::game::combat::attack::{ATTACK_IMPACT, COMMAND_PENDING};
use crate::game::commands::SUCCESSFUL;
use crate::test_support::trace::Trace;

/// The events of the flow, on the hero's script.
const EVENTS: [(Who, i32); 3] = [
    (Who::Hero, COMMAND_PENDING),
    (Who::Hero, ATTACK_IMPACT),
    (Who::Hero, COMMAND_COMPLETE),
];
/// The facts of the flow.
const FACTS: [Fact; 3] = [Fact::AttackUnderWay, Fact::ImpactQueued, Fact::FoeDead];

/// When a fight is saved with its swing's ATTACK_IMPACT queued and loaded, the game shall in this order: the attack
/// under way and the blow queued at once, the blow run at the first drain, the attack's success; never COMMAND_PENDING.
/// [world: a_save_writes_every_queued_event_in_the_queues_order (WriteEventQueue 0x0064A9D0),
/// a_loaded_queue_is_appended_in_file_order_at_its_times (AIMaster::Load 0x0064AAD0); saves:
/// a_loaded_games_clocks_go_on_from_the_save (EC::WorldTimer::Load 0x00A36010); commands: a_saved_command_under_way_comes_back_under_way_with_its_list
/// (CurrentActionQueue::Read 0x00747100), a_swing_or_conjure_saved_set_up_counts_down_what_was_left (SubAction::RemainingMs
/// 0x007A1AE0), a_steps_end_runs_command_complete_inside_the_step (SendCommandComplete 0x00743DD0); scripting:
/// an_event_the_objects_update_queues_waits_for_the_next_frames_drain (World_Update 0x0064B010 at 0x0064B047)]
#[test]
fn a_fight_loaded_goes_on_from_its_saved_blow_to_the_attacks_success() {
    let mut fight = scene(Role::Fighter);
    fight.order_attack();
    fight.frames_until(Fact::ImpactQueued);
    let saved = fight.saved();
    let pending_before = fight.ran(Who::Hero, COMMAND_PENDING);
    assert_eq!(pending_before, 1, "the swing's pending ran before the save");
    let mut loaded = None;
    let trace = Trace::run(
        &mut loaded,
        |s: &mut Option<Scene>| s.as_mut().map_or_else(Vec::new, |s| s.look(&EVENTS, &FACTS)),
        |s| *s = Some(Scene::load(Role::Fighter, &saved)),
        MOST_FRAMES,
        |s| s.as_mut().expect("loaded").frame(),
    );
    let under_way = Seen::Is(Fact::AttackUnderWay);
    let queued = Seen::Is(Fact::ImpactQueued);
    let blow = Seen::Heard(Who::Hero, ATTACK_IMPACT);
    let complete = Seen::Heard(Who::Hero, COMMAND_COMPLETE);
    trace.in_order(&[under_way, queued, blow, Seen::Is(Fact::FoeDead), complete]);
    // Each step's own timing: the command and the queue as the save had them before any frame; the blow at the first
    // frame's drain; the saved swing's own end, its pending not asked again.
    trace.happened_immediately(&under_way);
    trace.happened_immediately(&queued);
    trace.at_next_update(&blow);
    trace.never(&Seen::Heard(Who::Hero, COMMAND_PENDING));
    assert_eq!(trace.count(&blow), 1, "the saved blow once");
    let mut loaded = loaded.expect("loaded");
    assert_eq!(
        (loaded.completed_with(Who::Hero), loaded.previous(Who::Hero)),
        (SUCCESSFUL, ATTACK),
        "the attack's success"
    );
}
