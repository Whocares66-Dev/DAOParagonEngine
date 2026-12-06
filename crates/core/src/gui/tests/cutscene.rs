//! Tests of the cutscene and movie commands and the requests they file.

use super::*;

// LoadCutscene (0x0066D230) pops its cut's name as a resource (StackPopResource at 0x0066D2A3), as shipped scripts push
/// it: bhm000ar_generic_area's `bhmcs_intro.cut`, the Harrowing's intro, which stalled every new mage game when the
/// name was popped as a string.
#[test]
fn load_cutscene_0x0066d230_takes_the_cut_as_a_resource() {
    use crate::test_support::call;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    // The fourth and fifth arguments are arrays (StackPopArray at 0x0066D336 and 0x0066D34A), here empty.
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("bhmcs_intro.cut", c, 1, &[], &[], 0),
    );
    assert_eq!(w.cutscenes_asked().len(), 1, "the cut is asked for");
    assert_eq!(w.cutscenes_asked()[0].0, "bhmcs_intro.cut");
    assert!(w.cutscenes_asked()[0].1.is_empty(), "no tag, no binding (0x0066D491)");
}

/// LoadCutscene's arguments in the exe's pop order: a resource (0x0066D2A3), an object (0x0066D2E3), an int
/// (0x0066D322), the tags array (0x0066D336), the objects array (0x0066D34A) and an int (0x0066D35E).
fn load_cutscene_args(
    cut: &str,
    player: u32,
    immediately: i32,
    tags: &[&str],
    objects: &[u32],
    weapons: i32,
) -> Vec<Value> {
    vec![
        Value::Resource(Arc::from(cut)),
        Value::Object(player),
        Value::Int(immediately),
        Value::array(
            crate::scripting::value::STRINGS,
            tags.iter().map(|t| Value::String(Arc::from(*t))).collect(),
        ),
        Value::array(
            crate::scripting::value::OBJECTS,
            objects.iter().map(|&o| Value::Object(o)).collect(),
        ),
        Value::Int(weapons),
    ]
}

/// LoadCutscene (0x0066D230) pops its six arguments and no more: a value the script pushed below them stays on the
/// stack, and the script goes on to its end.
#[test]
fn load_cutscene_0x0066d230_pops_its_six_arguments_only() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let args = load_cutscene_args("cut", c, 1, &["a"], &[c], 0);
    let mut ops = vec![Op::Const(Value::Int(99))];
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(action(LOAD_CUTSCENE, 6));
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    machine
        .run(&script, &mut crate::scripting::delivery::functions(&mut w))
        .unwrap();
    assert_eq!(machine.stack(), [Value::Int(99)], "only the six arguments are popped");
    assert_eq!(w.cutscenes_asked(), [("cut".to_owned(), vec![("a".to_owned(), c)])]);
}

/// LoadCutscene binds each tag of the fourth argument to the object at the same index of the fifth (the loop at
/// 0x0066D493-0x0066D4EA, BindObjectIdToActorByTag 0x007E3390), in the tags' order.
#[test]
fn load_cutscene_0x0066d230_binds_each_tag_to_the_object_at_its_index() {
    use crate::test_support::call;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "b", w.module(), Vec3::ZERO);
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("cut", c, 1, &["first", "second", "third"], &[b, a, c], 0),
    );
    assert_eq!(
        w.cutscenes_asked(),
        [(
            "cut".to_owned(),
            vec![
                ("first".to_owned(), b),
                ("second".to_owned(), a),
                ("third".to_owned(), c)
            ]
        )]
    );
}

/// LoadCutscene reads none of oPlayer, bPlayImmediately and bActorsHaveWeapons after popping them: the cut asked for
/// and its bindings are the same whatever they hold.
#[test]
fn load_cutscene_0x0066d230_ignores_its_player_and_flags() {
    use crate::test_support::call;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("cut", c, 1, &["t"], &[c], 0),
    );
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("cut", other, 0, &["t"], &[c], 1),
    );
    call(
        &mut w,
        c,
        LOAD_CUTSCENE,
        &load_cutscene_args("cut", OBJECT_INVALID, 7, &["t"], &[c], -3),
    );
    assert_eq!(w.cutscenes_asked().len(), 3);
    assert!(w.cutscenes_asked().iter().all(|r| *r == w.cutscenes_asked()[0]));
    assert_eq!(
        w.game_mode_controller().mode(),
        World::default().game_mode_controller().mode(),
        "asking switches no mode"
    );
}

/// LoadCutscene only asks: the mode is requested once the host has the cut loaded (#367 review 3.4), so a cut that
/// fails to read switches nothing and fires no event 60.
#[test]
fn a_cutscene_asked_switches_no_mode_until_loaded() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    told(&mut world);
    world.ask_cutscene("broken".into(), Vec::new());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(told(&mut world).is_empty());
    assert_eq!(world.cutscenes_asked().len(), 1);
    let (name, replacements) = world.cutscenes_asked_mut().remove(0);
    world.load_cutscene(name, replacements);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Explore,
        "filed, not switched (0x0066D467)"
    );
    world.tick(world.clock().now); // the controller's update takes it (0x00641F9A)
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert_eq!(
        world
            .conversation_state()
            .cutscene_mode
            .request()
            .map(|r| r.name.as_str()),
        Some("broken")
    );
}

/// A queued cutscene request with no cut to play is refused by the mode (`GameModeCutscene::AcceptData` 0x00691D20) and
/// the take goes on to the next: the world never sits in cutscene mode with nothing to play.
#[test]
fn a_cutscene_request_without_its_cut_is_not_taken() {
    let mut world = World::default();
    world
        .game_mode_controller_mut()
        .insert_request(crate::gui::ModeRequest {
            mode: GameMode::Cutscene,
            force: true,
            ..Default::default()
        });
    world.ask_and_take(GameMode::Dialog, true);
    world.leave_dialogue();
    assert_ne!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert!(world.conversation_state().cutscene_mode.request().is_none());
}

/// A second LoadCutscene while a cut plays waits on the controller's stack (GameModeCutscene's `IsFinished` 0x006922D0
/// holds the take), and the first cut's end takes it straight: cutscene to cutscene, one event 60 (5, 5), the world
/// held through, and no explore between, so explore's enter (its auto level-up, 0x0070E966) does not run. That is also
/// how a cut the first one's end script loads follows it (`GameModeCutscene::Leave` 0x00692450 runs the script before
/// the take).
#[test]
fn a_second_cut_waits_for_the_first_and_follows_it_with_no_explore_between() {
    let mut world = World::default();
    let change = GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.load_cutscene("first".into(), Vec::new());
    world.tick(world.clock().now); // the controller's update takes it (0x00641F9A)
    assert_eq!(
        world
            .conversation_state_mut()
            .cutscene_mode
            .take_request()
            .map(|r| r.name),
        Some("first".to_owned())
    );
    told(&mut world);
    world.interface_mut().auto_level_requests.clear();
    world.load_cutscene("second".into(), Vec::new());
    world.tick(world.clock().now);
    assert!(
        world.conversation_state().cutscene_mode.request().is_none(),
        "the first plays on"
    );
    assert!(told(&mut world).is_empty());
    world.leave_cutscene();
    assert_eq!(
        world
            .conversation_state()
            .cutscene_mode
            .request()
            .map(|r| r.name.as_str()),
        Some("second")
    );
    assert_eq!(
        told(&mut world),
        [(change, GameMode::Cutscene, vec![GameMode::Cutscene])]
    );
    assert!(world.world_held());
    assert!(world.interface().auto_level_requests.is_empty());
}

/// PlayMovie (0x0065ECB0) pops its name with StackPopResource (0x0065ECFB): a top cell that is no resource (a string's
/// tag 5, an int, an empty stack) fails the command at the `JNZ` 0x0065ED02 with -639, before any movie is queued or
/// mode asked for.
#[test]
fn play_movie_0x0065ecb0_fails_for_a_cell_that_is_no_resource() {
    for cells in [vec![Value::String("intro".into())], vec![Value::Int(1)], vec![]] {
        let mut world = World::default();
        world.ask_and_take(GameMode::Combat, false);
        let ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
        assert!(call(&mut world, ops, PLAY_MOVIE, 1).is_err());
        assert!(world.interface().movies.is_empty());
        assert!(!world.game_mode_controller().request_waiting());
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
    }
}

/// The movie mode (GameModeMovie, vftable 0x00B11604: slots 10 and 12 false, 11 `IsFinished` 0x006DC3A0) takes no
/// request while its queue plays; its end (`Finish` 0x006DC040) is the controller's take, the stack first, then the
/// base slot, not the mode it was entered from. It holds no world clock (its Enter 0x006DBDA0 calls no
/// `SetWorldClocksStopped`): the world's time runs on through it, only its pass is skipped. PlayMovie asks for it
/// whatever the name (0x006DC6CE).
#[test]
fn a_movie_holds_no_clock_waits_out_requests_and_ends_into_the_stack_then_the_base() {
    let mut world = World::default();
    let change = GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Combat, false);
    world.enter_gui_mode(false);
    let play = |name: &str| vec![Op::Const(Value::Resource(name.into())), action(PLAY_MOVIE, 1), Op::Retn];
    run(&mut world, play(""));
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Gui,
        "filed, not switched (0x006DC6D0)"
    );
    world.tick(world.clock().now); // the open screen is interruptible: the controller's update takes it (0x00641F9A)
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    assert!(world.interface().movies.is_empty(), "an empty name queues nothing");
    told(&mut world);
    world.tick(10.0);
    world.tick(15.0);
    assert_eq!(world.clock().now, 15.0, "the world's clock runs through a movie");
    assert!(world.update_held(world.module()), "but its pass is skipped");
    world.ask_and_take(GameMode::Pregame, false);
    world.ask_and_take(GameMode::Explore, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    world.leave_movie();
    assert_eq!(told(&mut world), [(change, GameMode::Pregame, vec![GameMode::Movie])]);
    // With nothing on the stack, the base slot (explore, asked meanwhile), not the screen the movie came from.
    world.ask_and_take(GameMode::Movie, false);
    told(&mut world);
    world.leave_movie();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
}
