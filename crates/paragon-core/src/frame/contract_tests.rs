//! The frame's requirements, each the order of a step against the host's parts, read over one walk of the frame
//! ([`walk_frame`]): what the host saw of the game at each part it was handed.

use super::*;
use crate::game_modes::game_mode_controller::NoHost;
use crate::gui::GameMode;
use crate::gui::tutorials::user_set_paused;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// Fixture: the host's clock at the frame, seconds since the start.
const ELAPSED: f64 = 1.0;
/// Fixture: the frame's seconds.
const SECONDS: f32 = 0.05;

/// One frame walked with no scripts, `at` told the game as it stands at each host part.
fn walk(w: &mut World, at: &mut dyn FnMut(&World, HostPart)) -> Dispatched {
    let mut f = crate::scripting::delivery::functions(w);
    walk_frame(&mut f.game, &mut NoHost, ELAPSED, SECONDS, &OpenHost, &mut |f, part| {
        at(f.world, part);
    })
}

/// When a frame begins, the game shall in this order advance the world clock, switch the mode, run the switch's host
/// part, then the client pass's host part, both under the mode entered and the frame's clock; a mode entered that runs
/// no world (the party picker's) runs no client pass at all. [FrameUpdate 0x005D7560: WorldTimer::Advance 0x00A35A10
/// before GameModeController::Update 0x00641F90; SwitchMode at 0x00641F9A before ClientAIMaster::Update at 0x00641FC0,
/// which runs only where the mode's RunsWorld (slot +0x48, 0x00641FA8) answers true]
#[test]
fn the_host_parts_run_under_the_mode_the_switch_entered_and_the_frames_clock() {
    for (mode, client) in [(GameMode::Gui, true), (GameMode::PartyPicker, false)] {
        let mut w = World::default();
        w.set_game_mode(mode, false);
        let mut seen = Vec::new();
        walk(&mut w, &mut |w, part| {
            if matches!(part, HostPart::Switched | HostPart::Client) {
                seen.push((part, w.game_mode_controller().mode(), w.clock().now));
            }
        });
        let mut expected = vec![(HostPart::Switched, mode, ELAPSED)];
        if client {
            expected.push((HostPart::Client, mode, ELAPSED));
        }
        assert_eq!(seen, expected, "{mode:?}");
    }
}

/// When the frame's switch leaves a finished conversation, the game shall run the switch's host part with the mode
/// already left and before the client pass's. [GameModeController::Update 0x00641F90: SwitchMode at 0x00641F9A, the
/// dialogue mode's GameModeDialog::Leave 0x006910D0 (the party's step at 0x006911B2) inside it, before
/// ClientAIMaster::Update at 0x00641FC0]
#[test]
fn a_conversation_left_by_the_switch_is_left_at_the_switchs_host_part() {
    let mut w = World::default();
    w.ask_and_take(GameMode::Dialog, true);
    assert!(w.mark_dialogue_finished(), "fixture: the conversation finished");
    let mut seen = Vec::new();
    walk(&mut w, &mut |w, part| {
        if matches!(part, HostPart::Switched | HostPart::Client) {
            seen.push((part, w.game_mode_controller().mode()));
        }
    });
    assert_eq!(
        seen,
        [
            (HostPart::Switched, GameMode::Explore),
            (HostPart::Client, GameMode::Explore)
        ]
    );
}

/// An active creature of `level` in the hero's area.
fn creature(w: &mut World, level: i32) -> u32 {
    let area = w.place(w.hero()).expect("the hero").area;
    let id = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    w.activity_mut(id).expect("made").active = true;
    crate::ai::ai_level::store_ai_level(w, id, level);
    id
}

/// An event due now, queued for `to`.
fn queue_due(w: &mut World, to: u32) {
    let mut event = crate::scripting::events::EventData::new(crate::scripting::event_types::heartbeat2::KIND);
    event.target = to;
    w.add_event_now(event.target, event);
}

/// When a frame runs the world, the game shall run the client pass's host part and then the projectiles before the
/// drain, and the drain before the first object's update: an event due at the frame's head is still queued at both
/// host parts of the client pass and delivered by the creature's update. [GameModeController::Update 0x00641F90:
/// ClientAIMaster::Update 0x0064A2D0 at 0x00641FC0, its walk's slot +0x160 at 0x0064A463 and CProjectileManager::Update
/// 0x00679D20 last (0x0064A4D2..0x0064A4F2), then World_Update 0x0064B010 at 0x00641FD1, its drain at 0x0064B047 before
/// the levels' walk at 0x0064B064]
#[test]
fn the_client_pass_and_the_projectiles_run_before_the_drain() {
    let mut w = World::default();
    let c = creature(&mut w, 0);
    queue_due(&mut w, c);
    let mut seen = Vec::new();
    walk(&mut w, &mut |w, part| match part {
        HostPart::Client | HostPart::Projectiles => seen.push((part, w.queue_len())),
        HostPart::Step(turn) if turn.id == c => seen.push((part, w.queue_len())),
        _ => {}
    });
    let kinds: Vec<(&str, usize)> = seen
        .iter()
        .map(|(part, queued)| {
            let name = match part {
                HostPart::Client => "client",
                HostPart::Projectiles => "projectiles",
                _ => "step",
            };
            (name, *queued)
        })
        .collect();
    assert_eq!(kinds, [("client", 1), ("projectiles", 1), ("step", 0)]);
}

/// Fixture: a plot action of the shown set, its cooldown, seconds.
const ACTION: i32 = 1;
const ACTION_COOLDOWN: f32 = 10.0;

/// When a frame runs, the game shall run the mode's update after the world's: the module's plot-action cooldown counts
/// down by the frame's seconds after the last object's update, not before it. [GameModeController::Update 0x00641F90:
/// World_Update at 0x00641FD1, then the mode's slot +0x20 at 0x00641FEA; GameMode::Update 0x00694640, the module at
/// 0x006946AC; ArmyControl::UpdateCooldowns 0x006FC7B0]
#[test]
fn the_modes_update_runs_after_the_objects_updates() {
    let mut w = World::default();
    let c = creature(&mut w, 0);
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    w.plots_mut().actions.load_table([(ACTION, 1)]);
    w.plots_mut().actions.set_state(ACTION, 1);
    w.plots_mut().actions.set_set(1);
    w.plots_mut()
        .actions
        .set_plot_action_cooldown(ACTION, ACTION_COOLDOWN, 0, 0, 0, "");
    let mut at_step = None;
    walk(&mut w, &mut |w, part| {
        if matches!(part, HostPart::Step(turn) if turn.id == c) {
            at_step = Some(w.plots().actions.cooldowns[&ACTION].remaining);
        }
    });
    assert_eq!(at_step, Some(ACTION_COOLDOWN), "not yet at the object's update");
    assert_eq!(
        w.plots().actions.cooldowns[&ACTION].remaining,
        ACTION_COOLDOWN - SECONDS,
        "counted down after it"
    );
}

/// Whether the creature's commands' step ran in one frame walked.
fn steps(w: &mut World, c: u32) -> bool {
    let mut stepped = false;
    walk(w, &mut |_, part| {
        if matches!(part, HostPart::Step(turn) if turn.id == c) {
            stepped = true;
        }
    });
    stepped
}

/// ReturnToStartMenu queues Pregame with its data (0x005DD51F -> SetGameMode 0x006414A0); Update calls SwitchMode
/// only at 0x00641F9A, before the world pass at 0x00641FD1. A request from an object's step cannot change the mode
/// or abort the remaining objects this frame.
#[test]
fn a_request_from_an_objects_step_waits_until_the_next_frames_head() {
    let mut w = World::default();
    w.slice_mut().set_clock(|| 0);
    let a = creature(&mut w, 4);
    let b = creature(&mut w, 0);
    let mut seen = Vec::new();
    let mut f = crate::scripting::delivery::functions(&mut w);
    walk_frame(&mut f.game, &mut NoHost, ELAPSED, SECONDS, &OpenHost, &mut |f, part| {
        if let HostPart::Step(turn) = part {
            if turn.id == a {
                f.world.return_to_start_menu(false);
            }
            seen.push((turn.id, f.world.game_mode_controller().mode()));
        }
    });
    assert!(seen.contains(&(a, GameMode::Explore)));
    assert!(seen.contains(&(b, GameMode::Explore)));
    let mut next = Vec::new();
    walk(&mut w, &mut |w, part| {
        next.push((part, w.game_mode_controller().mode()));
    });
    assert_eq!(next[0], (HostPart::Switched, GameMode::Pregame));
    assert!(next.iter().all(|(_, mode)| *mode == GameMode::Pregame));
}

/// World_Update returns before its drain (0x0064B027 versus 0x0064B047) and area-list tail (0x0064B203) while
/// clocks are stopped. Resuming runs the pending drain before the first object and then advances the area cursor.
#[test]
fn a_held_frame_keeps_its_queue_and_area_cursor_until_resume() {
    let mut w = World::default();
    w.slice_mut().set_clock(|| 0);
    let c = creature(&mut w, 0);
    queue_due(&mut w, c);
    w.module_lists_mut().area_cursor = 1;
    w.set_held(true);
    assert!(!steps(&mut w, c));
    assert_eq!(w.queue_len(), 1);
    assert_eq!(w.module_lists().area_cursor, 1);
    w.set_held(false);
    let mut at_step = None;
    walk(&mut w, &mut |w, part| {
        if matches!(part, HostPart::Step(turn) if turn.id == c) {
            at_step = Some((w.queue_len(), w.module_lists().area_cursor));
        }
    });
    assert_eq!(at_step, Some((0, 1)));
    assert_eq!(w.module_lists().area_cursor, 0);
}

/// When the pause key's message is handled, the game shall update no object in the frame it is handled in: the input's
/// dispatch comes before the frame, so the frame's objects' update already finds the game paused. [EclipseGame::Update
/// 0x00412EB0: the dispatch before FrameUpdate 0x005D7560; UserTogglePauseMessage, GameModeController::HandleMessage
/// 0x006403C0, SetPaused 0x005D6740 with byPlayer 1 at 0x006403C7; World_Update 0x0064B010 takes no creature while
/// paused]
#[test]
fn the_pause_key_holds_the_frame_it_is_pressed_in() {
    let mut running = World::default();
    let c = creature(&mut running, 0);
    assert!(steps(&mut running, c), "fixture: unpaused, the creature's update runs");
    let mut w = World::default();
    let c = creature(&mut w, 0);
    assert!(user_set_paused(&mut crate::game::Game::bare(&mut w), true));
    assert!(!steps(&mut w, c));
}

/// When a click's message queues an event at the input's dispatch, the game shall deliver it in the drain of the frame
/// it was queued in, before the frame's first object update. [EclipseGame::Update 0x00412EB0: the dispatch before
/// FrameUpdate 0x005D7560; World_Update 0x0064B010's drain at 0x0064B047 before the levels' walk at 0x0064B064]
#[test]
fn a_clicks_order_is_queued_before_this_frames_drain() {
    let mut w = World::default();
    let c = creature(&mut w, 0);
    queue_due(&mut w, c);
    let mut at_step = None;
    walk(&mut w, &mut |w, part| {
        if matches!(part, HostPart::Step(turn) if turn.id == c) {
            at_step = Some(w.queue_len());
        }
    });
    assert_eq!(at_step, Some(0), "delivered before the creature's update");
}

/// CCObject::SetActive (0x00698CD0) stamps ObjectTimer::Update (0x006FA1D0) on activation.
/// CCCreature::Update (0x006BE4B0) reads the same timer for its actions and effects at that instant.
#[test]
fn ecs_proof_reactivated_creature_has_one_timer_at_its_turn() {
    let mut w = World::default();
    let c = creature(&mut w, 4);
    walk(&mut w, &mut |_, _| {});
    w.set_active(c, false);
    let mut observed = None;
    let mut f = crate::scripting::delivery::functions(&mut w);
    walk_frame(
        &mut f.game,
        &mut NoHost,
        ELAPSED + 0.05,
        SECONDS,
        &OpenHost,
        &mut |game, part| match part {
            HostPart::Projectiles => {
                game.world.set_active(c, true);
                crate::ai::ai_level::store_ai_level(game.world, c, 4);
            }
            HostPart::Step(turn) if turn.id == c => {
                let effects = game.world.activity(c).unwrap().timer.step_ms();
                observed = Some((effects, game.world.update_ms(c, 0.0)));
            }
            _ => {}
        },
    );
    assert_eq!(observed, Some((0, 0.0)));
}
