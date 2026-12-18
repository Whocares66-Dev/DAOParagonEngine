use super::*;
use crate::game::Game;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::state::object::ObjectType;

/// A world whose slice clock stands still, so every object of a level is taken in a frame however long the machine
/// takes over it: `AIMaster::UpdateObjects` (0x0064B010) takes an object past a level's first only while the
/// microseconds since the level opened are within its budget (the clock read at 0x0064B0C0), and on a loaded machine the real clock
/// runs past a budget between two objects and leaves the second for the next frame. A test of the budget sets a clock
/// of its own.
fn world() -> World {
    let mut w = World::default();
    w.slice_mut().set_clock(|| 0);
    w
}

fn creature(w: &mut World, tag: &str, level: i32) -> u32 {
    let area = w.place(w.hero()).unwrap().area;
    let id = w.add(ObjectType::Creature, tag, "", area, Vec3::ZERO);
    w.activity_mut(id).unwrap().active = true;
    crate::ai::ai_level::store_ai_level(w, id, level);
    id
}

/// An active placeable in the hero's area.
fn placeable(w: &mut World) -> u32 {
    let area = w.place(w.hero()).unwrap().area;
    let p = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
    w.activity_mut(p).unwrap().active = true;
    p
}

/// Fixture: an area cursor off the start of the module's list, so a step of the list is seen (no list here: the
/// step past its end puts the cursor back to 0, 0x006FA77D).
const CURSOR_OFF_START: usize = 1;

/// `World_Update` (0x0064B010) tests the app's hold byte (+0x100) first and returns (`JNZ` 0x0064B027): with the
/// world held in a mode that runs the world, no object is updated and the module's area list does not step.
#[test]
fn world_update_0x0064b010_does_nothing_while_the_world_is_held() {
    let mut w = world();
    let c = creature(&mut w, "c", 1);
    w.ask_and_take(crate::gui::GameMode::Explore, true);
    w.ask_and_take(crate::gui::GameMode::Cutscene, true);
    // The hold byte alone: the mode put back to one that runs the world, the cut's hold kept.
    w.game_mode_controller_mut()
        .set_mode_for_test(crate::gui::GameMode::Explore);
    assert!(w.world_held(), "fixture: held");
    w.module_lists_mut().area_cursor = CURSOR_OFF_START;
    let mut stepped = Vec::new();
    run(&mut w, 16.0, &mut |_, id| stepped.push(id));
    assert!(stepped.is_empty(), "{stepped:?}");
    assert!(w.update_skipped(c));
    assert_eq!(
        w.module_lists().area_cursor,
        CURSOR_OFF_START,
        "the area list did not step"
    );
}

/// `World_Update` (0x0064B010) steps the module's area list once after the levels' walk (`JMP 0x005FE200` at
/// 0x0064B203): while the objects update, the list has not stepped; after them, it has.
#[test]
fn world_update_0x0064b010_steps_the_area_list_after_the_levels() {
    let mut w = world();
    let c = creature(&mut w, "c", 0);
    w.module_lists_mut().area_cursor = CURSOR_OFF_START;
    let mut during = Vec::new();
    run(&mut w, 16.0, &mut |f, id| {
        during.push((id, f.world.module_lists().area_cursor));
    });
    assert!(during.contains(&(c, CURSOR_OFF_START)), "{during:?}");
    assert!(during.iter().all(|(_, cursor)| *cursor == CURSOR_OFF_START));
    assert_eq!(w.module_lists().area_cursor, 0, "stepped once, past the end of no list");
}

/// The order of the frame is each creature whole, level 4 to 0 (World_Update 0x0064B010): a creature's step runs
/// before the next creature's update begins, so the next one's update sees what the step did. A's step kills C: C's
/// own step never runs in the frame (the host's step skips the dead), and B's `ClearTargetIfGone` (0x007C3490, in
/// B's statue block, after A's step) clears B's target on C in the same frame.
#[test]
fn a_creature_killed_by_an_earlier_step_does_not_step_and_its_attackers_see_it_dead() {
    let mut w = world();
    let a = creature(&mut w, "a", 4);
    let b = creature(&mut w, "b", 3);
    let c = creature(&mut w, "c", 1);
    w.creature_data_mut(b).combat.set_attack_target(Some(c));
    let mut stepped = Vec::new();
    run(&mut w, 16.0, &mut |f, id| {
        if f.world.creature_dead(id) || id == f.world.hero() {
            return;
        }
        stepped.push(id);
        if id == a {
            f.world.set_dead_for_test(c, true);
        }
    });
    assert_eq!(stepped, [a, b], "the dead creature's step does not run");
    assert_eq!(
        w.creature_data(b).combat.attack_target(),
        None,
        "B saw C dead in the same frame"
    );
}

/// A creature past the budget is untouched in every respect this frame: its update's parts do not run (here its
/// heartbeat's clock does not move) and its step is not called; next frame it runs right after its level's
/// always-run first creature, from the cursor (LevelList::NextObject 0x0064AC10, +0x10).
#[test]
fn a_creature_past_the_budget_is_untouched_and_runs_next_frame() {
    let mut w = world();
    let clock = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(0));
    let c = clock.clone();
    w.slice_mut()
        .set_clock(move || c.load(std::sync::atomic::Ordering::Relaxed));
    let ids: Vec<u32> = (0..9).map(|i| creature(&mut w, &format!("w{i}"), 1)).collect();
    for id in &ids {
        w.creature_data_mut(*id).heartbeat = Some(1000.0);
    }
    let frame = |w: &mut World| {
        let mut stepped = Vec::new();
        run(w, 16.0, &mut |f, id| {
            if id == f.world.hero() {
                return;
            }
            stepped.push(id);
            // Each update costs 50 us of level 1's 192: four fit.
            clock.fetch_add(50, std::sync::atomic::Ordering::Relaxed);
        });
        stepped
    };
    frame(&mut w);
    let first = frame(&mut w);
    assert_eq!(first.len(), 4);
    let left: Vec<u32> = ids.iter().copied().filter(|i| !first.contains(i)).collect();
    for id in &left {
        assert_eq!(w.creature_data(*id).timers.heartbeat_s, 0.0, "{id} was not updated");
    }
    let second = frame(&mut w);
    assert!(left.contains(&second[0]) && !first.contains(&second[0]));
}

/// A placeable is in AI level 0's list from its making (`CCPlaceable::InitFields`, `SetAILevel(this, 0)` at
/// 0x0074EF7A) and runs its own update at its turn (`CCPlaceable::Update` 0x0074DA40): a command of it that a past
/// step finished ends at its step's head, and an effect whose time is up ends then, not before its turn.
#[test]
fn a_placeable_updates_in_level_zero_its_finished_command_ending_at_its_turn() {
    let mut w = world();
    let p = placeable(&mut w);
    finish_a_command(&mut w, p);
    frame(&mut w, 16.0);
    assert_eq!(w.slice().list(0), &[p], "the placeable is level 0's");
    assert!(
        w.orders(p).unwrap().current.is_none(),
        "its finished command ended at its turn"
    );
}

/// One frame of `ms` milliseconds with no scripts, `step` standing for the host's command step.
fn run(w: &mut World, ms: f32, step: &mut dyn FnMut(&mut Game<'_>, u32)) {
    update_creatures(&mut Game::bare(w), ms, false, &OpenHost, step);
}

/// One frame of `ms` milliseconds with no scripts and no step.
fn frame(w: &mut World, ms: f32) {
    run(w, ms, &mut |_, _| {});
}

#[test]
fn approach_timer_counts_only_the_creatures_own_updates_even_without_a_body() {
    let mut w = world();
    let walker = creature(&mut w, "walking", 1);
    let frozen = creature(&mut w, "frozen", 1);
    let statue = creature(&mut w, "statue", 1);
    w.creature_data_mut(statue).statue.is_statue = true;
    frame(&mut w, 16.0);
    for id in [walker, frozen, statue] {
        w.creature_data_mut(id).timers.approach = crate::game::approach::Approach::new(0.03);
    }
    w.insert_frozen(frozen);
    frame(&mut w, 16.0);
    assert_eq!(w.creature_data(walker).timers.approach.countdown_ms, 14);
    assert_eq!(w.creature_data(frozen).timers.approach.countdown_ms, 30);
    assert_eq!(w.creature_data(statue).timers.approach.countdown_ms, 30);
    w.clear_frozen();
    frame(&mut w, 16.0);
    assert_eq!(w.creature_data(frozen).timers.approach.countdown_ms, -2);
    assert!(w.creature_data_mut(walker).timers.approach.timed_out(Some(0.03)));
}

/// `CCCreature::Update` (0x006BE4B0) called on a creature directly (`Conversation::SendAmbientContinue` 0x007F26F0
/// at 0x007F27B3) is a whole update of its own, its commands' step included (0x006BE958), given the time its
/// `ObjectTimer` read at the call (0x006BE58D): the frames a conversation held the creature. It is not the pass's
/// turn: the pass then updates the creature again at its own turn, with the time since the call.
#[test]
fn update_0x006be4b0_called_out_of_turn_runs_whole_with_the_held_time_before_the_pass_takes_the_creature() {
    let mut w = world();
    let c = creature(&mut w, "c", 1);
    w.creature_data_mut(c).heartbeat = Some(1000.0);
    for _ in 0..2 {
        frame(&mut w, 16.0);
    }
    let before = w.creature_data(c).timers.heartbeat_s;
    w.insert_frozen(c);
    for _ in 0..5 {
        frame(&mut w, 16.0);
    }
    w.clear_frozen();
    assert_eq!(w.creature_data(c).timers.heartbeat_s, before, "held: no update");
    let grant = (w.slice().due(c), w.update_ms(c, 0.0));
    crate::conversation::scene_objects::send_ambient_continue(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
    );
    assert_eq!(w.creature_data(c).timers.heartbeat_s, before + 0.080_000_006);
    assert_eq!(
        (w.slice().due(c), w.update_ms(c, 0.0)),
        grant,
        "the direct grant ends on return"
    );
    let mut stepped = Vec::new();
    run(&mut w, 16.0, &mut |f, id| {
        stepped.push((id, f.world.update_ms(id, 0.0)));
    });
    let own: Vec<f32> = stepped.iter().filter(|(id, _)| *id == c).map(|(_, ms)| *ms).collect();
    assert_eq!(own, [16.0], "then its turn of the pass, counted from the call");
    // The heartbeat's clock (+0xC9C) counted both updates' seconds (0x006BE89C).
    let counted = before + 0.080_000_006 + 0.016;
    assert_eq!(w.creature_data(c).timers.heartbeat_s, counted);
}

/// Fixture: a scripted effect type, one with no native remove handler, so its end raises REMOVE_EFFECT.
const SCRIPTED_EFFECT: i32 = 1100;

/// A temporary [`SCRIPTED_EFFECT`] of `duration_ms`.
fn scripted_effect(duration_ms: i32) -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        id: 1,
        kind: SCRIPTED_EFFECT,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        duration_ms,
        ..Default::default()
    }
}

/// An instant effect: its holder's next age drops it (`EffectsManager::Update` 0x007A1500).
fn instant_effect() -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        duration_type: crate::game::effects::DURATION_INSTANT,
        ..Default::default()
    }
}

/// `id` given a wait command that a past step finished, still its current one.
fn finish_a_command(w: &mut World, id: u32) {
    let wait = crate::game::commands::CommandData {
        kind: crate::game::commands::WAIT,
        ..Default::default()
    };
    w.add_command(id, wait);
    assert!(w.start_next(id, &crate::game::NoTables).is_some());
    w.complete(&crate::game::NoTables, id, crate::game::commands::SUCCESSFUL);
}

/// `CCPlaceable::Update` (0x0074DA40) runs `ObjectTimer::Update` (0x006FA1D0) on its own timer first and always
/// (CALL at 0x0074DA54): the first update only sets the timer (0 ms), and each later one is given the milliseconds
/// since the placeable's own last update.
#[test]
fn update_0x0074da40_the_first_update_sets_the_timer_and_the_next_are_given_the_time_since() {
    let mut w = world();
    let p = placeable(&mut w);
    let mut given = Vec::new();
    for ms in [16.0, 100.0, 40.0] {
        frame(&mut w, ms);
        given.push(w.update_ms(p, 0.0));
    }
    assert_eq!(given, [0.0, 100.0, 40.0]);
}

/// `CCPlaceable::Update` (0x0074DA40) updates its effects holder on every update (+0x70 slot +0x10, `UpdateEffects`
/// 0x007A1800, CALL at 0x0074DA72): a timed effect stays while its time is not up and ends at the placeable's first
/// turn after it is.
#[test]
fn update_0x0074da40_a_timed_effect_ends_at_the_placeables_turn_once_its_time_is_up() {
    let mut w = world();
    let p = placeable(&mut w);
    let ends = w.clock().now + 10.0;
    w.effects_mut(p).unwrap().push(scripted_effect(10000));
    frame(&mut w, 16.0);
    assert_eq!(w.effects(p).unwrap().len(), 1, "its time is not up");
    w.clock_mut().now = ends + 1.0;
    assert_eq!(w.effects(p).unwrap().len(), 1, "not before its turn");
    frame(&mut w, 16.0);
    assert!(w.effects(p).unwrap().is_empty(), "ended at its turn");
}

/// `CCPlaceable::Update` (0x0074DA40) updates the effects holder (0x0074DA72) before it steps the commands
/// (0x0074DA78), and `CCItem::Update` (0x00752B40) likewise (0x00752B62 before 0x00752B68): the REMOVE_EFFECT of an
/// effect whose time is up runs while the command a past step finished is still the current one, and the command
/// ends after it, in the same update.
#[test]
fn update_0x0074da40_and_0x00752b40_the_effects_end_before_the_finished_command_does() {
    use crate::scripting::commands::names::{GET_COMMAND_TYPE, GET_CURRENT_COMMAND, INT_TO_STRING, PRINT_STRING};
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use std::sync::Arc;
    /// The object's script: PrintString(IntToString(GetCommandType(GetCurrentCommand(OBJECT_SELF))), 0).
    struct Handler(Arc<Script>);
    impl crate::scripting::events::Scripts for Handler {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "object_events").then(|| self.0.clone())
        }
    }
    let action = |command, args| Op::Action { command, args };
    let mut scripts = Handler(Arc::new(Script::assemble(
        "object_events",
        vec![
            Op::Const(Value::Int(0)),
            Op::SelfObject,
            action(GET_CURRENT_COMMAND, 1),
            action(GET_COMMAND_TYPE, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ],
    )));
    let makers: [fn(&mut World) -> u32; 2] = [placeable, |w| item(w, Some(0))];
    for make in makers {
        let mut w = world();
        let id = make(&mut w);
        finish_a_command(&mut w, id);
        w.script_state_mut(id).unwrap().script = "object_events".into();
        w.effects_mut(id).unwrap().push(scripted_effect(0));
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        update_creatures(&mut f.game, 16.0, false, &OpenHost, &mut |_, _| {});
        assert_eq!(
            f.game.printed().first(),
            Some(&crate::game::commands::WAIT.to_string()),
            "the REMOVE_EFFECT ran with the command still current: {:?}",
            f.game.printed()
        );
        assert!(w.effects(id).unwrap().is_empty(), "the effect ended");
        assert!(w.orders(id).unwrap().current.is_none(), "then the command did");
    }
}

/// The tail of `CCPlaceable::Update` (0x0074DA7D-0x0074DA9B) runs nothing: the item location at +0x678 is the
/// `ItemRepository` `InitFields` (0x0074EA90) puts there, and slot +4 of its vtable 0x00B26558, jumped to when its
/// dirty byte is set, is `Stub::NoOp` (0x005BDCF0). A placeable that holds an item is updated with its items as
/// they were and nothing sent to it.
#[test]
fn update_0x0074da40_the_tail_leaves_a_placeables_items_as_they_were() {
    let mut w = world();
    let p = placeable(&mut w);
    let area = w.place(p).unwrap().area;
    let item = w.add(ObjectType::Item, "gem", "", area, Vec3::ZERO);
    w.holdings_mut(p).unwrap().inventory.push(item);
    w.take_due_for_test();
    for _ in 0..2 {
        frame(&mut w, 16.0);
    }
    assert_eq!(w.holdings(p).unwrap().inventory, [item]);
    assert!(w.get(item).is_some(), "the item is still there");
    let sent: Vec<_> = w
        .take_due_for_test()
        .into_iter()
        .filter(|(to, e)| *to == p || *to == item || e.target == p || e.target == item)
        .collect();
    assert!(sent.is_empty(), "nothing is sent: {sent:?}");
}

/// An active item in the hero's area, at the AI level a script gave it (`SetAILevel`, `ForScript_SetAILevel`
/// 0x0064B480); `None` leaves it at the -1 it is made with.
fn item(w: &mut World, level: Option<i32>) -> u32 {
    let area = w.place(w.hero()).unwrap().area;
    let i = w.add(ObjectType::Item, "gem", "", area, Vec3::ZERO);
    w.activity_mut(i).unwrap().active = true;
    if let Some(level) = level {
        crate::ai::ai_level::set_ai_level(w, i, level);
    }
    i
}

/// An item a script gave a level stays in that level's list from frame to frame and is taken by the pass, its own
/// update run (`CCItem::Update` 0x00752B40, slot 87); an item with no level (-1) is in no list.
#[test]
fn update_0x00752b40_an_item_a_script_levelled_stays_listed_and_one_without_is_in_none() {
    let mut w = world();
    let levelled = item(&mut w, Some(2));
    let plain = item(&mut w, None);
    for ms in [16.0, 40.0] {
        frame(&mut w, ms);
        assert!(w.slice().list(2).contains(&levelled), "still level 2's");
        assert!((0..5).all(|l| !w.slice().list(l).contains(&plain)), "-1 is in no list");
    }
    assert_eq!(w.update_ms(levelled, 0.0), 40.0, "its update read its timer");
}

/// `CCItem::Update` (0x00752B40) updates its effects holder (+0x70 slot +0x10, `UpdateEffects` 0x007A1800, CALL at
/// 0x00752B62): a levelled item's timed effect ends at its first turn after its time is up; an unlevelled item's
/// stays.
#[test]
fn update_0x00752b40_a_levelled_items_timed_effect_ends_at_its_turn() {
    let mut w = world();
    let levelled = item(&mut w, Some(0));
    let plain = item(&mut w, None);
    let ends = w.clock().now + 10.0;
    for i in [levelled, plain] {
        w.effects_mut(i).unwrap().push(scripted_effect(10000));
    }
    frame(&mut w, 16.0);
    assert_eq!(w.effects(levelled).unwrap().len(), 1, "its time is not up");
    w.clock_mut().now = ends + 1.0;
    frame(&mut w, 16.0);
    assert!(w.effects(levelled).unwrap().is_empty(), "ended at its turn");
    assert_eq!(w.effects(plain).unwrap().len(), 1, "never updated");
}

/// An item with a command a past step finished, at the given level.
fn finished_item(w: &mut World, level: Option<i32>) -> u32 {
    let i = item(w, level);
    finish_a_command(w, i);
    i
}

/// `CCItem::Update` (0x00752B40) steps its commands (`StepCommands` 0x0073D320, CALL at 0x00752B68): a levelled
/// item's command finished at an earlier step ends at its turn; an unlevelled item's stays current.
#[test]
fn update_0x00752b40_a_levelled_item_ends_its_finished_command_at_its_turn() {
    let mut w = world();
    let levelled = finished_item(&mut w, Some(1));
    let plain = finished_item(&mut w, None);
    frame(&mut w, 16.0);
    assert!(
        w.orders(levelled).unwrap().current.is_none(),
        "its finished command ended"
    );
    assert!(w.finished(plain), "not updated: still current, still finished");
}

/// An item no script gave a level is made in no list (`CCItem::CCItem` 0x00756A40 calls no `SetAILevel`; it holds
/// -1), so `CCItem::Update` (0x00752B40) never runs for it: frame after frame it is given no time, an effect whose
/// time is up stays and a command a past step finished stays current.
#[test]
fn update_0x00752b40_an_item_no_script_levelled_is_never_updated() {
    let mut w = world();
    let plain = finished_item(&mut w, None);
    w.effects_mut(plain).unwrap().push(scripted_effect(0));
    for ms in [16.0, 40.0, 16.0] {
        w.clock_mut().now += 1.0;
        frame(&mut w, ms);
    }
    assert_eq!(w.effects(plain).unwrap().len(), 1, "its effects holder is not updated");
    assert!(w.finished(plain), "its commands are not stepped");
    assert!(
        (0..5).all(|l| !w.slice().list(l).contains(&plain)),
        "it is in no level's list"
    );
    assert_eq!(
        w.update_ms(plain, 16.0),
        0.0,
        "its update is given no time: its timer was never read"
    );
}

/// A trigger with a command a past step finished, its active byte as given.
fn finished_trigger(w: &mut World, active: bool) -> u32 {
    let area = w.place(w.hero()).unwrap().area;
    let t = w.add(ObjectType::Trigger, "trap", "", area, Vec3::ZERO);
    w.activity_mut(t).unwrap().active = true;
    finish_a_command(w, t);
    w.activity_mut(t).unwrap().active = active;
    t
}

/// `CCTrigger::Update` (0x00798DB0) steps its commands (`StepCommands` at 0x00798DCD): at its turn in level 0 an
/// active trigger's command finished at an earlier step ends. An inactive trigger's finished command stays current:
/// `World_Update` (0x0064B010) passes it by and `StepCommands` (0x0073D320) tests the active byte +0x2C5 at its
/// head.
#[test]
fn update_0x00798db0_an_active_trigger_ends_its_finished_command_at_its_turn() {
    let mut w = world();
    let active = finished_trigger(&mut w, true);
    let inactive = finished_trigger(&mut w, false);
    frame(&mut w, 16.0);
    assert!(w.slice().list(0).contains(&active), "the trigger is level 0's");
    assert!(
        w.orders(active).unwrap().current.is_none(),
        "its finished command ended"
    );
    assert!(w.finished(inactive), "still current, still finished");
}

/// `CCTrigger::Update` (0x00798DB0) calls only `ObjectTimer::Update` and `StepCommands`: no effects holder (a
/// placeable's slot +0x10, 0x0074DA72), so a trigger's effects do not age at its turn while a placeable's do.
#[test]
fn update_0x00798db0_a_trigger_ages_no_effects() {
    let mut w = world();
    let area = w.place(w.hero()).unwrap().area;
    let with_instant = |w: &mut World, kind: ObjectType| {
        let id = w.add(kind, "o", "", area, Vec3::ZERO);
        w.activity_mut(id).unwrap().active = true;
        w.effects_mut(id).unwrap().push(instant_effect());
        id
    };
    let trigger = with_instant(&mut w, ObjectType::Trigger);
    let placeable = with_instant(&mut w, ObjectType::Placeable);
    for _ in 0..2 {
        frame(&mut w, 16.0);
    }
    assert!(w.effects(placeable).unwrap().is_empty(), "the placeable's aged");
    assert_eq!(w.effects(trigger).unwrap().len(), 1, "the trigger's did not");
}

/// A turn that changes another creature's level moves it at once (`AIMaster::SetAILevel` 0x0064B400:
/// `LevelList::Remove` 0x0064B210 from its list, `AddUnique` 0x0064B2B0 to the end of the new one), so the pass
/// under way meets it in its new level, once: B, moved by A's step from level 1 to level 2, runs in level 2's turn
/// and not in level 1's. The cursor is not moved by the list's change (+0x10 is left as it was), so level 2's walk,
/// stepping it on first, starts at B.
#[test]
fn a_level_changed_in_a_turn_moves_the_creature_in_the_pass_under_way() {
    let mut w = world();
    let a = creature(&mut w, "a", 4);
    let c = creature(&mut w, "c", 2);
    let b = creature(&mut w, "b", 1);
    let mut stepped = Vec::new();
    run(&mut w, 16.0, &mut |f, id| {
        if id == f.world.hero() {
            return;
        }
        stepped.push(id);
        if id == a {
            crate::ai::ai_level::store_ai_level(f.world, b, 2);
        }
    });
    assert_eq!(stepped, [a, b, c]);
    assert_eq!(w.slice().list(2), &[c, b]);
    assert!(w.slice().list(1).is_empty());
}

/// An area of effect ages its effects at its turn, after its duration's countdown (`CCAreaOfEffectObject::Update`
/// 0x007E4AF0: the effects holder at 0x007E4C43); one whose duration is used up destroys itself and returns before
/// (0x007E4C18), its effects left as they were.
#[test]
fn an_area_of_effect_ages_its_effects_unless_its_duration_ran_out() {
    let aoe = |w: &mut World, duration_ms: u32| {
        let area = w.place(w.hero()).unwrap().area;
        let id = w.add(ObjectType::AreaOfEffect, "aoe", "", area, Vec3::ZERO);
        w.activity_mut(id).unwrap().active = true;
        w.insert_part(
            id,
            crate::game::combat::aoe::AoeData {
                row: 0,
                shape: 0,
                radius: 1.0,
                width: 0.0,
                length: 0.0,
                creator: crate::scripting::value::OBJECT_INVALID,
                duration_ms,
                duration_type: crate::game::effects::DURATION_TEMPORARY,
                ability: 0,
                flags: 0,
                stationary: true,
                linked: false,
                corners: [Vec2::ZERO; 4],
                owner: crate::scripting::value::OBJECT_INVALID,
                attached: 0,
                effect: 0,
                heartbeat_pending: false,
            },
        );
        w.effects_mut(id).unwrap().push(instant_effect());
        id
    };
    let mut w = world();
    let lasting = aoe(&mut w, 60_000);
    let spent = aoe(&mut w, 0);
    // Two frames: the first update of each only sets its ObjectTimer.
    for _ in 0..2 {
        frame(&mut w, 16.0);
    }
    assert!(w.effects(lasting).unwrap().is_empty(), "aged at its turn");
    assert!(
        !w.effects(spent).unwrap().is_empty(),
        "the one that destroyed itself returned before its effects were aged"
    );
    // Its destroy comes due in the next drain with its owner gone (neither an area nor an object), so the handler
    // goes on to `CCObject::EventHandler` and the area of effect is destroyed (0x007E4AAA).
    assert!(w.next_due().is_none());
    assert!(w.get(spent).is_none(), "destroyed by the drain");
}

/// `CCAreaOfEffectObject::Update` (0x007E4AF0) runs `StepCommands` (0x0073D320, at 0x007E4C52) only when it goes
/// on: an area of effect whose duration lasts ends its finished command with success at its turn; one whose
/// duration is used up destroys itself and returns at 0x007E4C3A, before the step, its finished command still
/// current.
#[test]
fn update_0x007e4af0_steps_the_commands_only_of_an_area_of_effect_that_goes_on() {
    let aoe = |w: &mut World, duration_ms: u32| {
        let area = w.place(w.hero()).unwrap().area;
        let id = w.add(ObjectType::AreaOfEffect, "aoe", "", area, Vec3::ZERO);
        w.activity_mut(id).unwrap().active = true;
        w.insert_part(
            id,
            crate::game::combat::aoe::AoeData {
                duration_ms,
                duration_type: crate::game::effects::DURATION_TEMPORARY,
                heartbeat_pending: false,
                ..Default::default()
            },
        );
        w.add_command(
            id,
            crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ints: vec![1000],
                ..Default::default()
            },
        );
        assert!(w.start_next(id, &crate::game::NoTables).is_some());
        w.complete(&crate::game::NoTables, id, crate::game::commands::SUCCESSFUL);
        id
    };
    let mut w = world();
    let lasting = aoe(&mut w, 60_000);
    let spent = aoe(&mut w, 0);
    frame(&mut w, 16.0);
    assert!(
        w.orders(lasting).unwrap().current.is_none(),
        "its finished command ended"
    );
    assert!(w.finished(spent), "destroying itself, its step not run");
    assert!(w.activity(spent).unwrap().destroy_pending);
}

/// AIMaster::UpdateObjects (0x0064B010) visits levels 4 through 0. LevelList starts at cursor zero
/// (0x0064B290) and NextObject (0x0064AC10) increments before reading, so a pair runs second then first.
#[test]
fn the_frame_walks_levels_high_to_low_starting_after_each_cursor() {
    for _ in 0..9 {
        let mut w = world();
        // The hero already occupies the first slot of level 4 (RestoreState, 0x006A8AC0).
        let ids = [1, 4, 2, 1, 3, 0, 2]
            .into_iter()
            .enumerate()
            .map(|(i, level)| creature(&mut w, &format!("c{i}"), level))
            .collect::<Vec<_>>();
        let mut order = Vec::new();
        run(&mut w, 16.0, &mut |_, id| order.push(id));
        assert_eq!(
            order,
            [ids[1], w.hero(), ids[4], ids[6], ids[2], ids[3], ids[0], ids[5]]
        );
    }
}

/// `CCCreature::Update` (0x006BE4B0) decides once, at its head, what of it runs: nothing where it returns there
/// (0x006BE4D9, the active byte); the Combatant block (0x006BE77F) holds perception and, inside it, the statue
/// block (0x006BE7A9) the party's update for the controlled creature (0x006BE876) and the twitch's second call
/// where the ambient flag is clear (0x006BE87B); the ambient flag (0x006BE5F4) gives the twitch's first call
/// (0x006BE6D2) instead.
#[test]
fn turn_of_0x006be4b0_decides_each_block_once_at_the_head() {
    /// Fixture: the controlled creature's AI level (`CSERVERAIMASTER_AI_LEVEL_VERY_HIGH`).
    const CONTROLLED_LEVEL: i32 = 4;

    let mut w = world();
    let c = creature(&mut w, "c", 1);
    let turn = turn_of(&w, c).expect("an active creature in a level list is updated");
    assert!(turn.combatant_block && turn.statue_block && !turn.ambient && !turn.controlled);
    assert!(turn.twitch_in_statue_block() && !turn.twitch_in_ambient() && !turn.party_update());
    // A statue: perception still, nothing of the statue block, so no twitch's second call.
    w.creature_data_mut(c).statue.is_statue = true;
    let turn = turn_of(&w, c).unwrap();
    assert!(turn.combatant_block && !turn.statue_block && !turn.twitch_in_statue_block());
    // A non-combatant: neither block.
    w.creature_data_mut(c).statue.is_statue = false;
    w.creature_data_mut(c).profile.combatant = 1;
    let turn = turn_of(&w, c).unwrap();
    assert!(!turn.combatant_block && !turn.statue_block);
    // The ambient flag: the twitch's first call, never its second.
    w.creature_data_mut(c).profile.combatant = 0;
    w.script_state_mut(c)
        .unwrap()
        .locals
        .ints
        .insert("AMBIENT_SYSTEM_STATE".into(), 1);
    let turn = turn_of(&w, c).unwrap();
    assert!(turn.twitch_in_ambient() && !turn.twitch_in_statue_block());
    // The controlled creature's statue block runs the party's update.
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    crate::ai::ai_level::store_ai_level(&mut w, hero, CONTROLLED_LEVEL);
    assert!(turn_of(&w, hero).is_some_and(|t| t.controlled && t.party_update()));
    // Inactive: the update returns at its head, and nothing of it runs.
    w.activity_mut(c).unwrap().active = false;
    assert_eq!(turn_of(&w, c), None);
}

/// `CCCreature::Update` (0x006BE4B0) returns at its head for a conversation's participant (0x006BE51C), before its
/// `ObjectTimer` is read (0x006BE58D): none of its update runs, its step included, while it is one, and its first
/// update after is given all the time since its last (0x006BE59A, `[ObjectTimer+8]`), which its heartbeat counts
/// (0x006BE89C).
#[test]
fn update_0x006be4b0_a_participant_runs_nothing_and_is_given_all_its_time_after() {
    let mut w = world();
    let c = creature(&mut w, "c", 1);
    w.creature_data_mut(c).heartbeat = Some(1000.0);
    let frame = |w: &mut World, ms: f32| {
        let mut stepped = false;
        run(w, ms, &mut |_, id| stepped |= id == c);
        stepped
    };
    // The first update only sets the timer.
    assert!(frame(&mut w, 100.0));
    w.insert_frozen(c);
    for _ in 0..3 {
        assert!(!frame(&mut w, 100.0), "a participant's step does not run");
        assert_eq!(w.creature_data(c).timers.heartbeat_s, 0.0);
    }
    w.remove_frozen(c);
    assert!(frame(&mut w, 100.0));
    let counted = w.creature_data(c).timers.heartbeat_s;
    assert!((counted - 0.4).abs() < 1e-4, "{counted}");
}

/// The heartbeat (0x006BE889) is outside the Combatant (0x006BE786) and statue (0x006BE7A9) blocks: a statue and a
/// non-combatant count it too. With the interval (+0xC98) above 0, the update's seconds are added to +0xC9C and,
/// strictly past the interval (0x006BE8BA), HEARTBEAT2 (0x51, 0x006BE904) is queued with float 0 the sum
/// (0x006BE90B), the creature its creator and delivery recipient, and the sum reset to 0 (0x006BE946).
#[test]
fn update_0x006be4b0_a_statue_and_a_non_combatant_beat_with_the_sum_as_float_0() {
    let mut w = world();
    let statue = creature(&mut w, "s", 1);
    let idle = creature(&mut w, "n", 1);
    w.creature_data_mut(statue).statue.is_statue = true;
    w.creature_data_mut(idle).profile.combatant = 1;
    for c in [statue, idle] {
        w.creature_data_mut(c).heartbeat = Some(0.05);
    }
    for ms in [16.0, 100.0] {
        frame(&mut w, ms);
    }
    let beats: Vec<_> = w
        .take_due_events_for_test()
        .into_iter()
        .filter(|e| e.kind == crate::game::creature_update::HEARTBEAT2)
        .collect();
    for c in [statue, idle] {
        let e = beats.iter().find(|e| e.creator == c).expect("beat");
        assert_eq!(
            e.target,
            crate::scripting::value::OBJECT_INVALID,
            "no target field (0x006BE901..0x006BE918)"
        );
        assert_eq!(e.data.floats(), [0.1]);
        assert_eq!(w.creature_data(c).timers.heartbeat_s, 0.0);
    }
}

/// At exactly the interval the heartbeat does not beat (0x006BE8C1 `JP` past it when the interval is not below the
/// sum), and an interval of 0 counts nothing (0x006BE896).
#[test]
fn update_0x006be4b0_the_heartbeat_beats_only_strictly_past_a_positive_interval() {
    let mut w = world();
    let at = creature(&mut w, "a", 1);
    let off = creature(&mut w, "o", 1);
    w.creature_data_mut(at).heartbeat = Some(0.25);
    w.creature_data_mut(off).heartbeat = Some(0.0);
    for ms in [16.0, 250.0] {
        frame(&mut w, ms);
    }
    assert!(
        !w.take_due_events_for_test()
            .iter()
            .any(|e| e.kind == crate::game::creature_update::HEARTBEAT2)
    );
    assert_eq!(w.creature_data(at).timers.heartbeat_s, 0.25);
    assert_eq!(w.creature_data(off).timers.heartbeat_s, 0.0);
}

/// The commands' step (`StepCommands`, 0x006BE958) is the update's last call, after the heartbeat (0x006BE889): at
/// the step the heartbeat has counted this update's seconds.
#[test]
fn update_0x006be4b0_the_step_runs_after_the_heartbeat() {
    let mut w = world();
    let c = creature(&mut w, "c", 1);
    w.creature_data_mut(c).heartbeat = Some(1000.0);
    let mut seen = Vec::new();
    for ms in [16.0, 100.0] {
        run(&mut w, ms, &mut |f, id| {
            if id == c {
                seen.push(f.world.creature_data(c).timers.heartbeat_s);
            }
        });
    }
    assert_eq!(seen, [0.0, 0.1]);
}

/// With no turn nothing of the update runs, its step included: an inactive creature's step is never called
/// (0x006BE4D9 jumps past `StepCommands`, 0x006BE958).
#[test]
fn a_creature_whose_update_returns_at_its_head_does_not_step() {
    /// Fixture: one frame's milliseconds.
    const FRAME_MS: f32 = 16.0;

    let mut w = world();
    let a = creature(&mut w, "a", 1);
    let b = creature(&mut w, "b", 1);
    w.activity_mut(b).unwrap().active = false;
    let mut stepped = Vec::new();
    run(&mut w, FRAME_MS, &mut |_, id| stepped.push(id));
    assert!(stepped.contains(&a) && !stepped.contains(&b), "{stepped:?}");
}
