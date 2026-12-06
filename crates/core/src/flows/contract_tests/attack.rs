//! The flow of an attack: from the player's order to the blow, the foe's death and the marker of the loot in its bag.

use super::*;
use crate::game::commands::PLAYER_COMMAND_ADDED;
use crate::gui::explore_actions::ORDER_RECEIVED;
use crate::scripting::event_types::death::KIND as DEATH;
use crate::scripting::event_types::{attack_impact, command_pending};
use crate::test_support::trace::Trace;

/// The events of the flow: the hero's order, its swing's pending and its blow; the foe's death.
const EVENTS: [(Who, i32); 5] = [
    (Who::Hero, PLAYER_COMMAND_ADDED),
    (Who::Hero, ORDER_RECEIVED),
    (Who::Hero, command_pending::KIND),
    (Who::Hero, attack_impact::KIND),
    (Who::Foe, DEATH),
];
/// The facts of the flow.
const FACTS: [Fact; 5] = [
    Fact::Swung,
    Fact::MarkCrossed,
    Fact::FoeDead,
    Fact::BodyBag,
    Fact::Marker,
];

/// When the player orders an attack on a foe in reach, the game shall in this order: PLAYER_COMMAND_ADDED,
/// ORDER_RECEIVED, COMMAND_PENDING, the swing, its impact mark crossed, ATTACK_IMPACT run at the next frame, the foe
/// dead, its DEATH, its bag, its marker. [commands: a_players_command_runs_player_command_added_before_its_clear
/// (QueueCommand 0x0073CD10, Orders::Attack 0x007F6410, OrderReceived 0x007F6370: the open list's item 2); attack:
/// a_swings_command_pending_runs_before_its_clip_begins (Swing 0x007A87C0, SignalAttackPending 0x006A4000),
/// the_clips_impact_event_queues_attack_impact_from_the_main_hands_record (OnAnimEventAttackImpact 0x006A6230,
/// RaiseAttackImpact 0x006A6080 with no delay); scripting: the_frames_drain_comes_after_the_client_pass
/// (DispatchAnimationEvents 0x0069A600 in ClientAIMaster::Update 0x0064A2D0 at 0x00641FC0, then the drain at
/// 0x0064B047); creature: a_write_of_health_to_0_or_below_kills_at_once (SetCreatureProperty 0x00669890,
/// OnHealthChanged 0x006BC4B0); effects: health_reaching_0_applies_the_creatures_own_death (ApplyDeathEffect
/// 0x007A1A40), death_runs_once_at_the_update_the_step_runs_out (ExecuteEffect 0x007AAC10); corpse:
/// a_body_bag_is_made_for_a_dead_creature_with_loot_or_forced,
/// a_new_body_bag_is_a_hidden_plot_interactive_empty_placeable (ForScript_SpawnBodyBag 0x006A91E0, AddInteractiveEffect
/// 0x0069B900)]
#[test]
fn an_attack_order_strikes_kills_and_leaves_the_foes_loot_marked() {
    let mut scene = scene(Role::Fighter);
    let trace = Trace::run(
        &mut scene,
        |s| s.look(&EVENTS, &FACTS),
        Scene::order_attack,
        MOST_FRAMES,
        Scene::frame,
    );
    let added = Seen::Heard(Who::Hero, PLAYER_COMMAND_ADDED);
    let told = Seen::Heard(Who::Hero, ORDER_RECEIVED);
    let pending = Seen::Heard(Who::Hero, command_pending::KIND);
    let swung = Seen::Is(Fact::Swung);
    let blow = Seen::Heard(Who::Hero, attack_impact::KIND);
    let dead = Seen::Is(Fact::FoeDead);
    let death = Seen::Heard(Who::Foe, DEATH);
    let bag = Seen::Is(Fact::BodyBag);
    let marker = Seen::Is(Fact::Marker);
    trace.in_order(&[
        added,
        told,
        pending,
        swung,
        Seen::Is(Fact::MarkCrossed),
        blow,
        dead,
        death,
        bag,
        marker,
    ]);
    // Each step's own timing, as its area states it: the order's two events inside the order; COMMAND_PENDING and the
    // clip's start in one step; the blow in the frame after its mark is crossed (the playhead moves after the frame's
    // update, the next frame's client pass hands the mark out and that frame's drain runs the blow); the foe dead
    // inside the blow's script; its bag and marker inside its DEATH's.
    trace.happened_immediately(&added);
    trace.happened_immediately(&told);
    trace.with(&pending, &swung);
    trace.at_update_after(&Seen::Is(Fact::MarkCrossed), &blow);
    trace.with(&blow, &dead);
    trace.with(&death, &bag);
    trace.with(&death, &marker);
    for once in [pending, blow, death] {
        assert_eq!(trace.count(&once), 1, "{once:?} once");
    }
}
