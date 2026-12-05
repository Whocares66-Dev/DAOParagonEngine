//! The frame's two passes over objects: the AI master's level pass (whose update lists, in what order, under what budget,
//! with what time) and the client master's walk of the shown objects, and the gates the frame asks before either.

use super::*;
use crate::gui::GameMode;

/// An update's real cost past the lowest level's budget (`AIMaster::UpdateObjects` 0x0064B010 reads the budgets from the
/// table ending at 0x00B06B0C): after one such update the level's time is spent.
const OVER_LEVEL_0_US: i64 = crate::ai::ai_slice::LEVEL_BUDGET_US[0] + 1;
/// A frame's milliseconds where a test does not count them.
const FRAME_MS: f32 = 16.0;
/// The client master's step this frame, in seconds.
const STEP: f32 = 0.016;

/// When the level pass runs, the AI master shall update each active object of the update lists in its level's turn,
/// level 4 first and 0 last, and never an inactive one. [`AIMaster::UpdateObjects` 0x0064B010: the levels from 4 down, slot
/// +0x15C called at 0x0064B160 only where the active byte +0x2C5 is set]
#[test]
fn an_object_is_updated_in_its_levels_turn_and_only_while_active() {
    let mut w = bare_world();
    let clock = slice_clock(&mut w);
    let low = listed(&mut w, 0);
    let high = listed(&mut w, 3);
    let inactive = listed(&mut w, 3);
    set_active(&mut w, inactive, false);
    let ran: Vec<u32> = level_pass(&mut w, &clock, FRAME_MS, false, 0)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ran, [high, low]);
}

/// When the level pass updates an object, the AI master shall tell it the world time since its own last update, 0 at its
/// first, not the frame's. [`ObjectTimer::Update` 0x006FA1D0 at the head of each class's `Update`; the pass hands down no
/// time, 0x0064B160]
#[test]
fn an_object_is_told_the_world_time_since_its_own_last_update() {
    let mut w = bare_world();
    let clock = slice_clock(&mut w);
    let a = listed(&mut w, 0);
    let b = listed(&mut w, 0);
    let mut told = Vec::new();
    for ms in [10.0, 20.0, 30.0, 40.0] {
        told.extend(level_pass(&mut w, &clock, ms, false, OVER_LEVEL_0_US));
    }
    assert_eq!(told, [(b, 0.0), (a, 0.0), (b, 50.0), (a, 70.0)]);
}

#[derive(Debug)]
struct RoundRobin {
    name: &'static str,
    loading: bool,
    served: usize,
}

/// When a level's objects outrun its budget, the AI master shall serve them round robin, one a frame from the level's
/// cursor, stepped before it reads; in the loading mode it shall serve all. [`AIMaster::UpdateObjects` 0x0064B010
/// (0x0064B0C0), `LevelList::NextObject` 0x0064AC10]
#[test]
fn a_level_past_its_budget_serves_its_objects_round_robin() {
    let rows = [
        RoundRobin {
            name: "a frame of play: one a frame",
            loading: false,
            served: 1,
        },
        RoundRobin {
            name: "the loading mode: all",
            loading: true,
            served: 2,
        },
    ];
    for row in rows {
        let mut w = bare_world();
        let clock = slice_clock(&mut w);
        let a = listed(&mut w, 0);
        let b = listed(&mut w, 0);
        let ran: Vec<u32> = level_pass(&mut w, &clock, FRAME_MS, row.loading, OVER_LEVEL_0_US)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(ran.len(), row.served, "{}", row.name);
        assert_eq!(
            ran[0], b,
            "{}: the cursor steps first, so the second listed goes first",
            row.name
        );
        if !row.loading {
            let next: Vec<u32> = level_pass(&mut w, &clock, FRAME_MS, false, OVER_LEVEL_0_US)
                .into_iter()
                .map(|(id, _)| id)
                .collect();
            assert_eq!(next, [a], "{}: the next frame, the next", row.name);
        }
    }
}

/// Ids given out of the order the objects join their level's list: a later object takes a lower id than the one before it.
const JOIN_IDS: [u32; 3] = [100, 300, 200];

/// When the level pass runs, the AI master shall update a level's objects in the order they joined its update list, from
/// the one after its cursor round to the cursor, whatever their ids. [`LevelList::AddUnique` 0x0064B2B0 (`push_back`);
/// `LevelList::NextObject` 0x0064AC10 (the cursor stepped before it reads, wrapping at the end);
/// `AIMaster::UpdateObjects` 0x0064B010 (the level ends where `NextObject` gives its first object again)]
#[test]
fn a_levels_objects_are_updated_in_the_order_they_joined_not_by_id() {
    let mut w = bare_world();
    let clock = slice_clock(&mut w);
    let [first, second, third] = JOIN_IDS.map(|id| listed_as(&mut w, id, 0));
    assert_eq!([first, second, third], JOIN_IDS, "each given the id asked");
    let ran: Vec<u32> = level_pass(&mut w, &clock, FRAME_MS, false, 0)
        .into_iter()
        .map(|(id, _)| id)
        .collect();
    assert_eq!(ran, [second, third, first]);
}

/// The bound each object's `Random` is drawn below.
const DRAW_BOUND: i32 = 1_000;

/// When the objects of a level each draw from `Random` in their updates, the AI master shall have them take the one
/// stream's values in the order it updates them. [`AIMaster::UpdateObjects` 0x0064B010: each object's update (slot
/// +0x15C at 0x0064B160) in turn; `Random` 0x0064EAB0 draws from the process's one `RandomGenerator` (`Next` 0x004E7050)]
#[test]
fn a_frames_draws_are_taken_in_the_order_the_pass_updates() {
    let mut w = bare_world();
    slice_clock(&mut w);
    let a = listed(&mut w, 0);
    let b = listed(&mut w, 0);
    let ahead = draws_ahead(&w, DRAW_BOUND, 2);
    assert_eq!(level_pass_drawing(&mut w, DRAW_BOUND), [(b, ahead[0]), (a, ahead[1])]);
}

/// When an object is made active again, the AI master shall tell its first update after it the time since it was made
/// active, not the time spent inactive. [`CCObject::SetActive` 0x00698CD0 steps the timer at 0x00698E17; `ObjectTimer::Update`
/// 0x006FA1D0]
#[test]
fn time_spent_inactive_is_not_handed_to_an_object() {
    let mut w = bare_world();
    let clock = slice_clock(&mut w);
    let c = listed(&mut w, 2);
    let told = |w: &mut World| {
        level_pass(w, &clock, FRAME_MS, false, 0)
            .into_iter()
            .find(|(id, _)| *id == c)
            .map(|(_, ms)| ms)
    };
    assert_eq!(told(&mut w), Some(0.0), "the first update stamps its timer");
    assert_eq!(told(&mut w), Some(FRAME_MS));
    set_active(&mut w, c, false);
    assert_eq!(told(&mut w), None, "inactive: no update");
    assert_eq!(told(&mut w), None);
    set_active(&mut w, c, true);
    assert_eq!(
        told(&mut w),
        Some(FRAME_MS),
        "the one frame since it was made active, not three"
    );
}

#[derive(Debug)]
struct Client {
    name: &'static str,
    hidden: bool,
    paused: bool,
    step: Option<f32>,
}

/// Whenever the world runs, the client master shall give each shown object its client update with the frame's step,
/// whatever the level pass reached; an unshown object, or a paused frame, gets none. [`ClientAIMaster::Update`
/// 0x0064A2D0: the step at 0x0064A2D9, slot +0x160 at 0x0064A463; the paused walk 0x0064A100]
#[test]
fn a_shown_object_gets_its_client_update_every_frame_outside_the_levels() {
    let rows = [
        Client {
            name: "shown, the level pass not reaching it",
            hidden: false,
            paused: false,
            step: Some(STEP),
        },
        Client {
            name: "off the shown list",
            hidden: true,
            paused: false,
            step: None,
        },
        Client {
            name: "the clocks stopped by the pause",
            hidden: false,
            paused: true,
            step: None,
        },
    ];
    for row in rows {
        let mut w = bare_world();
        let clock = slice_clock(&mut w);
        let a = listed(&mut w, 0);
        let b = listed(&mut w, 0);
        let ran = level_pass(&mut w, &clock, FRAME_MS, false, OVER_LEVEL_0_US);
        assert_eq!(ran.len(), 1, "{}: the level pass reached one of the two", row.name);
        let other = if ran[0].0 == a { b } else { a };
        if row.hidden {
            shown_at_once(&mut w, other, false);
        }
        if row.paused {
            assert!(pause(&mut w, true));
        }
        assert_eq!(client_step(&w, other, STEP), row.step, "{}", row.name);
    }
}

/// What holds the frame in a row of the gates.
#[derive(Clone, Copy, Debug)]
enum Frame {
    Running,
    Paused,
    Held,
    Mode(GameMode),
    /// A conversation plays and the object is one of its participants.
    Talking,
}

#[derive(Debug)]
struct GateRow {
    name: &'static str,
    frame: Frame,
    object_held: bool,
    other_held: bool,
}

/// While the game is paused, a cut holds the clocks or the mode does not run the world, the AI master shall hold every
/// object's update; a conversation shall hold its participants' alone. [`GameModeController::Update` 0x00641F90 at
/// 0x00641FA8, `AIMaster::UpdateObjects` 0x0064B010 at 0x0064B01C, `CCCreature::Update` 0x006BE4B0 at 0x006BE51C,
/// `SetPaused` 0x005D6740]
#[test]
fn the_frames_gates_hold_the_objects_updates() {
    #[rustfmt::skip]
    let rows = [
        GateRow { name: "explore runs all", frame: Frame::Running, object_held: false, other_held: false },
        GateRow { name: "the pause", frame: Frame::Paused, object_held: true, other_held: true },
        GateRow { name: "a cut's hold", frame: Frame::Held, object_held: true, other_held: true },
        GateRow { name: "the cutscene mode", frame: Frame::Mode(GameMode::Cutscene), object_held: true, other_held: true },
        GateRow { name: "a movie", frame: Frame::Mode(GameMode::Movie), object_held: true, other_held: true },
        GateRow { name: "the party picker", frame: Frame::Mode(GameMode::PartyPicker), object_held: true, other_held: true },
        GateRow { name: "a conversation's participant", frame: Frame::Talking, object_held: true, other_held: false },
    ];
    for row in rows {
        let mut w = bare_world();
        let module = w.module();
        let c = object(&mut w, module, ObjectType::Creature, "c", Vec3::ZERO);
        let other = object(&mut w, module, ObjectType::Creature, "o", Vec3::ZERO);
        match row.frame {
            Frame::Running => {}
            Frame::Paused => assert!(pause(&mut w, true)),
            Frame::Held => hold(&mut w, true),
            Frame::Mode(m) => switch_mode(&mut w, m),
            Frame::Talking => {
                switch_mode(&mut w, GameMode::Dialog);
                talking(&mut w, c, true);
            }
        }
        assert_eq!(update_held(&w, c), row.object_held, "{}", row.name);
        assert_eq!(update_held(&w, other), row.other_held, "{}", row.name);
        match row.frame {
            Frame::Paused => assert!(pause(&mut w, false)),
            Frame::Held => hold(&mut w, false),
            Frame::Mode(_) | Frame::Talking => {
                talking(&mut w, c, false);
                switch_mode(&mut w, GameMode::Explore);
            }
            Frame::Running => {}
        }
        assert!(!update_held(&w, c), "{}: let go", row.name);
    }
}

#[derive(Debug)]
struct WalkRow {
    name: &'static str,
    frame: Frame,
    held: bool,
}

/// While the game is paused, a cut holds the clocks or the mode does not run the world, the client master shall hold its
/// walk of the shown objects; a conversation holds none of it. [`GameModeController::Update` 0x00641F90 at 0x00641FA8,
/// `ClientAIMaster::Update` 0x0064A2D0's paused branch 0x0064A100]
#[test]
fn the_frames_gates_hold_the_client_masters_walk() {
    let rows = [
        WalkRow {
            name: "explore runs it",
            frame: Frame::Running,
            held: false,
        },
        WalkRow {
            name: "the pause",
            frame: Frame::Paused,
            held: true,
        },
        WalkRow {
            name: "a cut's hold",
            frame: Frame::Held,
            held: true,
        },
        WalkRow {
            name: "the cutscene mode",
            frame: Frame::Mode(GameMode::Cutscene),
            held: true,
        },
        WalkRow {
            name: "a movie",
            frame: Frame::Mode(GameMode::Movie),
            held: true,
        },
        WalkRow {
            name: "a conversation with a participant",
            frame: Frame::Talking,
            held: false,
        },
    ];
    for row in rows {
        let mut w = bare_world();
        let module = w.module();
        let c = object(&mut w, module, ObjectType::Creature, "c", Vec3::ZERO);
        match row.frame {
            Frame::Running => {}
            Frame::Paused => assert!(pause(&mut w, true)),
            Frame::Held => hold(&mut w, true),
            Frame::Mode(m) => switch_mode(&mut w, m),
            Frame::Talking => {
                switch_mode(&mut w, GameMode::Dialog);
                talking(&mut w, c, true);
            }
        }
        assert_eq!(client_held(&w), row.held, "{}", row.name);
    }
}

/// When the frame's update switches into a mode that does not run the world, the AI master shall hold the objects'
/// updates in that same frame, and let them go in the frame that switches out. [`GameModeController::Update` 0x00641F90:
/// `SwitchMode` at 0x00641F9A before the mode's slot +0x48 is asked at 0x00641FA8]
#[test]
fn the_switch_comes_before_the_worlds_gate_is_asked() {
    let mut w = bare_world();
    let module = w.module();
    let c = object(&mut w, module, ObjectType::Creature, "c", Vec3::ZERO);
    ask_mode(&mut w, GameMode::PartyPicker);
    assert!(!update_held(&w, c), "asked for, not entered: the world still runs");
    frame(&mut w, 1.0);
    assert!(update_held(&w, c), "entered at the head of this frame's update");
    finish_party_picker(&mut w);
    frame(&mut w, 2.0);
    assert!(!update_held(&w, c), "left at the head of this frame's update");
}

#[derive(Debug)]
struct Projectiles {
    name: &'static str,
    frame: Frame,
    step: f32,
    flown: bool,
}

/// Whenever the client master runs, it shall update the projectile manager with the world timer's frame step only where
/// the step is above 0; a paused, held or worldless frame updates none. [`ClientAIMaster::Update` 0x0064A2D0: the paused
/// branch returns at 0x0064A314, the test at 0x0064A4D2..0x0064A4DB, `CProjectileManager::Update` 0x00679D20]
#[test]
fn the_projectiles_fly_by_the_frames_step_above_0() {
    #[rustfmt::skip]
    let rows = [
        Projectiles { name: "a frame's step", frame: Frame::Running, step: 0.05, flown: true },
        Projectiles { name: "the least step above 0", frame: Frame::Running, step: f32::MIN_POSITIVE, flown: true },
        Projectiles { name: "a step of 0", frame: Frame::Running, step: 0.0, flown: false },
        Projectiles { name: "a step below 0", frame: Frame::Running, step: -0.05, flown: false },
        Projectiles { name: "a NaN step", frame: Frame::Running, step: f32::NAN, flown: false },
        Projectiles { name: "paused", frame: Frame::Paused, step: 0.05, flown: false },
        Projectiles { name: "held", frame: Frame::Held, step: 0.05, flown: false },
        Projectiles { name: "a mode that does not run the world", frame: Frame::Mode(GameMode::Cutscene), step: 0.05, flown: false },
    ];
    for row in rows {
        let mut w = bare_world();
        match row.frame {
            Frame::Paused => assert!(pause(&mut w, true)),
            Frame::Held => hold(&mut w, true),
            Frame::Mode(m) => in_mode(&mut w, m),
            Frame::Running | Frame::Talking => {}
        }
        let flown = projectile_step(&w, row.step);
        assert_eq!(flown.is_some(), row.flown, "{}", row.name);
        if row.flown {
            assert_eq!(flown, Some(row.step), "{}: the step itself is handed on", row.name);
        }
    }
}
