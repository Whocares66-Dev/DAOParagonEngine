//! The flow of a frame itself: its steps in the order core's frame walks them, each seen by what it leaves in the game,
//! read at the host's parts of the walk and after it.

use super::*;
use crate::frame::HostPart;
use crate::gui::GameMode;
use crate::test_support::trace::Trace;
use crate::world::World;

/// What a step of the frame leaves, or a host part reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mark {
    /// The world clock stands past where it stood before the frame.
    Clock,
    /// The mode is the one asked before the frame.
    Switched,
    /// The host part named began.
    Part(&'static str),
    /// The clip event raised before the frame has been handed out.
    HandedOut,
    /// The hero's running cooldown is shorter than before the frame.
    Cooled,
    /// The event queued for the hero before the frame is off the queue.
    Drained,
    /// The module's area list has stepped.
    AreaStepped,
    /// The module's plot-action cooldown is shorter than before the frame.
    ModuleCounted,
}

/// Fixture: an ability whose cooldown the hero has running, and that cooldown, seconds.
const COOLING: i32 = 10;
const COOLDOWN: f32 = 4.0;
/// Fixture: a plot action of the shown set, and its cooldown, seconds.
const ACTION: i32 = 1;
const ACTION_COOLDOWN: f32 = 10.0;
/// Fixture: the area list's cursor off its start, so a step of the list is seen (no list here: the step past its end
/// puts the cursor back to 0, 0x006FA77D).
const CURSOR_OFF_START: usize = 1;
/// Fixture: a clip mark of a kind no reader takes.
const UNREAD_MARK: u32 = 0x7F;

/// A host part's name in the marks.
fn name(part: HostPart) -> &'static str {
    match part {
        HostPart::Switched => "switched",
        HostPart::Client => "client",
        HostPart::Projectiles => "projectiles",
        HostPart::Twitch(_) => "twitch",
        HostPart::Statue(_) => "statue",
        HostPart::Step(_) => "step",
    }
}

/// Each mark that holds of `w` and is not in `seen` yet, added in the listing's order; `before` the clock before the frame.
fn note(w: &World, hero: u32, before: f64, seen: &mut Vec<Mark>) {
    let o = w.abilities(hero).expect("the hero");
    let holds = [
        (Mark::Clock, w.clock().now > before),
        (Mark::Switched, w.game_mode_controller().mode() == GameMode::Combat),
        (Mark::HandedOut, w.clip_events.waiting() == 0),
        (Mark::Cooled, o.cooldowns().remaining(COOLING, "") < COOLDOWN),
        (
            Mark::Drained,
            !w.pending_events()
                .iter()
                .any(|(to, q)| *to == hero && q.event.kind == crate::scripting::event_types::heartbeat2::KIND),
        ),
        (Mark::AreaStepped, w.module_lists().area_cursor != CURSOR_OFF_START),
        (
            Mark::ModuleCounted,
            w.plots().actions.cooldowns[&ACTION].remaining < ACTION_COOLDOWN,
        ),
    ];
    for (mark, now) in holds {
        if now && !seen.contains(&mark) {
            seen.push(mark);
        }
    }
}

/// The frame's flow: the scene, the clock before the frame, and the marks seen and not yet looked at, in order.
struct Walked {
    scene: Scene,
    before: f64,
    seen: Vec<Mark>,
}

impl Walked {
    /// The fighter's scene with something for each step of the frame to leave: the combat mode asked, a clip mark raised
    /// for the hero, its cooldown running, an event due for it, the area list's cursor off its start, the module's
    /// plot-action cooldown running for the hero as the controlled creature.
    fn new() -> Self {
        let mut scene = scene(Role::Fighter);
        let hero = scene.hero;
        let w = &mut scene.stage.w;
        w.set_game_mode(GameMode::Combat, false);
        w.abilities_mut(hero)
            .expect("the hero")
            .cooldowns_mut()
            .running(COOLING, "", COOLDOWN, COOLDOWN);
        let mut event = crate::scripting::events::EventData::new(crate::scripting::event_types::heartbeat2::KIND);
        event.target = hero;
        let at = w.world_ms();
        w.queue_delayed(crate::scripting::events::Queued {
            at,
            event,
            script: None,
        });
        w.module_lists_mut().area_cursor = CURSOR_OFF_START;
        w.party_state_mut().selection.put(&[hero]);
        w.plots_mut().actions.load_table([(ACTION, 1)]);
        w.plots_mut().actions.set_state(ACTION, 1);
        w.plots_mut().actions.set_set(1);
        w.plots_mut()
            .actions
            .set_plot_action_cooldown(ACTION, ACTION_COOLDOWN, 0, 0, 0, "");
        let before = w.clock().now;
        scene.stage.raise(hero, UNREAD_MARK, "");
        Self {
            scene,
            before,
            seen: Vec::new(),
        }
    }

    /// One frame of the scene, the marks noted at each host part, before and after it runs, and after the frame.
    fn frame(&mut self) {
        let (hero, before) = (self.scene.hero, self.before);
        let seen = &mut self.seen;
        self.scene.frame_seen(&mut |w, part, after| {
            note(w, hero, before, seen);
            if !after {
                seen.push(Mark::Part(name(part)));
            }
        });
        note(&self.scene.stage.w, hero, before, &mut self.seen);
    }
}

/// When a frame runs the world, the game shall in this order advance the clock and switch the mode, run the switch's
/// host part, run the client pass's host part (the clip events handed out), tick the shown creatures' cooldowns, fly
/// the projectiles, drain the due events, update each object, then step the area list and run the mode's update.
/// [frame: the module's head, steps 1 to 11, and its requirements
/// (the_host_parts_run_under_the_mode_the_switch_entered_and_the_frames_clock,
/// the_client_pass_and_the_projectiles_run_before_the_drain, the_modes_update_runs_after_the_objects_updates);
/// FrameUpdate 0x005D7560: WorldTimer::Advance 0x00A35A10; GameModeController::Update 0x00641F90: SwitchMode at
/// 0x00641F9A, ClientAIMaster::Update at 0x00641FC0 (DispatchAnimationEvents 0x0069A600, TickCooldowns 0x0071CA70,
/// CProjectileManager::Update 0x00679D20 last), World_Update at 0x00641FD1 (the drain at 0x0064B047, the levels from
/// 0x0064B064, UpdateAreaList at 0x0064B203), the mode's slot +0x20 at 0x00641FEA (GameMode::Update 0x00694640)]
#[test]
fn a_frame_runs_its_steps_in_the_exes_order() {
    let mut walked = Walked::new();
    let trace = Trace::run(&mut walked, |w| std::mem::take(&mut w.seen), |_| {}, 1, Walked::frame);
    let part = Mark::Part;
    trace.in_order(&[Mark::Clock, part("switched")]);
    trace.in_order(&[
        Mark::Switched,
        part("switched"),
        part("client"),
        Mark::HandedOut,
        Mark::Cooled,
        part("projectiles"),
        Mark::Drained,
        part("step"),
        Mark::AreaStepped,
    ]);
    trace.in_order(&[part("step"), Mark::ModuleCounted]);
    for mark in [
        Mark::Clock,
        Mark::Switched,
        Mark::Cooled,
        Mark::Drained,
        Mark::AreaStepped,
        Mark::ModuleCounted,
    ] {
        trace.at_next_update(&mark);
    }
}
