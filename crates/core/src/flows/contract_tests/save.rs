//! The flow of a fight saved and loaded: what the loaded game holds and does at its first frames, as the save had it.

use super::*;
use crate::game::combat::attack::COMMAND_PENDING;
use crate::scripting::event_types::heartbeat2::KIND as HEARTBEAT2;
use crate::test_support::trace::Trace;

/// The events of the flow, on the hero's script.
const EVENTS: [(Who, i32); 2] = [(Who::Hero, COMMAND_PENDING), (Who::Hero, HEARTBEAT2)];
/// The facts of the flow.
const FACTS: [Fact; 2] = [Fact::AttackUnderWay, Fact::HeartbeatQueued];
/// Fixture: the hero's heartbeat interval, seconds: its update queues HEARTBEAT2 once its time is strictly past it, a few
/// frames into the attack.
const HEARTBEAT_EVERY: f32 = 0.2;

/// The fight as the flow saves it: the attack under way, its swing begun (so its COMMAND_PENDING has run), and the
/// hero's heartbeat queued by its update.
fn saveable(fight: &mut Scene) -> bool {
    fight.holds(Fact::AttackUnderWay) && fight.holds(Fact::Swung) && fight.holds(Fact::HeartbeatQueued)
}

/// When a fight is saved with its attack under way and an event its update queued waiting for the next drain, and
/// loaded, the game shall in this order: the attack under way and the event queued at once, the event run at the first
/// frame's drain; never COMMAND_PENDING again. [world: a_save_writes_every_queued_event_in_the_queues_order
/// (WriteEventQueue 0x0064A9D0), a_loaded_queue_is_appended_in_file_order_at_its_times (AIMaster::Load 0x0064AAD0);
/// saves: a_loaded_games_clocks_go_on_from_the_save (EC::WorldTimer::Load 0x00A36010); commands:
/// a_saved_command_under_way_comes_back_under_way_with_its_list (CurrentActionQueue::Read 0x00747100); scripting:
/// an_event_the_objects_update_queues_waits_for_the_next_frames_drain (World_Update 0x0064B010 at 0x0064B047; the
/// heartbeat at 0x006BE889 queues HEARTBEAT2); the open list's item 6: the swing's own blow after the load]
#[test]
fn a_fight_loaded_goes_on_with_its_attack_and_delivers_what_its_update_queued() {
    let mut fight = scene(Role::Fighter);
    crate::test_support::creature_data_mut(fight.stage.w.get_mut(fight.hero).expect("the hero")).heartbeat =
        Some(HEARTBEAT_EVERY);
    fight.order_attack();
    for _ in 0..MOST_FRAMES {
        fight.frame();
        if saveable(&mut fight) {
            break;
        }
    }
    assert!(
        saveable(&mut fight),
        "fixture: saved with the attack under way, its swing begun and the heartbeat queued"
    );
    let saved = fight.saved();
    assert_eq!(
        fight.ran(Who::Hero, COMMAND_PENDING),
        1,
        "the swing's pending ran before the save"
    );
    let mut loaded = None;
    let trace = Trace::run(
        &mut loaded,
        |s: &mut Option<Scene>| s.as_mut().map_or_else(Vec::new, |s| s.look(&EVENTS, &FACTS)),
        |s| *s = Some(Scene::load(Role::Fighter, &saved)),
        MOST_FRAMES,
        |s| s.as_mut().expect("loaded").frame(),
    );
    let under_way = Seen::Is(Fact::AttackUnderWay);
    let queued = Seen::Is(Fact::HeartbeatQueued);
    let beat = Seen::Heard(Who::Hero, HEARTBEAT2);
    trace.in_order(&[under_way, queued, beat]);
    // Each step's own timing: the command and the queue as the save had them before any frame; the event at the first
    // frame's drain; the saved attack's pending not asked again.
    trace.happened_immediately(&under_way);
    trace.happened_immediately(&queued);
    trace.at_next_update(&beat);
    trace.never(&Seen::Heard(Who::Hero, COMMAND_PENDING));
    assert_eq!(trace.count(&beat), 1, "the saved event once");
}
