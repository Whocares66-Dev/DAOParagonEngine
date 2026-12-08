//! Tests of the HUD, status lines, floaty messages and icons, and the frame effects.

use super::*;

/// `HideHud` (the GUI mode with neither a panel nor a box) hides the HUD's scenes, their movies kept; `CloseHud`
/// 0x00606CF0 (any other mode, `OnGameModeChanged` 0x0060BC60) closes them, their movies dropped.
#[test]
fn close_hud_closes_the_movies_where_hide_hud_hides_them_0x00610860() {
    assert!(!views::hud_closed_on_mode(GameMode::Gui, views::Hud::Down));
    for mode in [
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Dead,
        GameMode::CharGen,
        GameMode::Loading,
    ] {
        assert!(views::hud_closed_on_mode(mode, views::Hud::Down), "{mode:?}");
    }
    // A shown HUD is not closed, nor one kept over a panel.
    assert!(!views::hud_closed_on_mode(GameMode::Explore, views::Hud::Up));
    assert!(!views::hud_closed_on_mode(GameMode::Gui, views::Hud::Panel));
}

#[test]
fn the_hud_follows_the_mode_and_the_panels() {
    // Explore and combat show it; a panel keeps part of it; the Escape menu's mode, the options, hides it.
    assert_eq!(views::hud_on_mode(GameMode::Explore, false, false, 0), views::Hud::Up);
    assert_eq!(views::hud_on_mode(GameMode::Combat, true, false, 0), views::Hud::Up);
    assert_eq!(views::hud_on_mode(GameMode::Gui, true, false, 0), views::Hud::Panel);
    assert_eq!(views::hud_on_mode(GameMode::Gui, false, false, 0), views::Hud::Down);
    // A box keeps it in the GUI mode only; creation needs a panel.
    assert_eq!(views::hud_on_mode(GameMode::Gui, false, true, 0), views::Hud::Panel);
    assert_eq!(views::hud_on_mode(GameMode::CharGen, false, true, 0), views::Hud::Down);
    assert_eq!(views::hud_on_mode(GameMode::CharGen, true, false, 0), views::Hud::Panel);
    // A save's load keeps it, an area's closes it; so does any other mode.
    assert_eq!(
        views::hud_on_mode(GameMode::Loading, false, false, 3),
        views::Hud::Panel
    );
    assert_eq!(views::hud_on_mode(GameMode::Loading, false, false, 7), views::Hud::Down);
    assert_eq!(views::hud_on_mode(GameMode::Dialog, false, false, 0), views::Hud::Down);
}

/// `SwitchMode` (0x00641D30) tells the GUI system at the switch, after the enter: a load's mode closes the HUD before
/// its first event, so a status line the loading mode's POSTLOADEXIT sends (area_core's area name) is lost, as the
/// exe's `FindMovie` (0x0063C26E) finds no floaty layer; back in explore the HUD is up and a line is shown.
#[test]
fn the_switch_closes_the_hud_before_the_new_modes_events() {
    let mut world = World::default();
    world.begin_loading(7);
    assert!(world.interface().hud_closed);
    world.interface_mut().display_status_message("The Fade", 0x00ff_ffff);
    assert!(world.interface().floaties.is_empty(), "lost with the HUD closed");
    // The load's end: the take goes to the standing explore.
    world.leave_loading();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(world.interface().hud, views::Hud::Up);
    assert!(!world.interface().hud_closed);
    world
        .interface_mut()
        .display_status_message("Target Required", TARGET_REQUIRED_COLOUR);
    assert_eq!(world.interface().floaties.len(), 1);
}

/// DisplayStatusMessage(sMessage, nColour), pushed last argument first.
fn status_call(message: Op, colour: Op) -> Vec<Op> {
    vec![colour, message, action(DISPLAY_STATUS_MESSAGE, 2), Op::Retn]
}

/// DISPLAYSTATUSMESSAGE 0x006623E0: the text and the colour, as popped, go to the GUI system's slot 0x5C (0x00662482),
/// the floaty layer's status line. It pops the string first (0x00662432) and the colour second (0x0066245E): the call's
/// first argument, on top, is the message. It pushes the colour dword as popped (0x00662473): a negative int keeps its
/// bits.
#[test]
fn display_status_message_0x006623e0_sends_the_text_and_colour_as_popped() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    run_status(&mut world, status_call(s("Game saved"), int(0x00AB_CDEF))).unwrap();
    run_status(&mut world, status_call(s(""), int(0))).unwrap();
    // The order swapped (an int on top): the string pop fails, nothing sent.
    assert!(run_status(&mut world, status_call(int(7), s("a"))).is_err());
    run_status(&mut world, status_call(s("x"), int(-1))).unwrap();
    run_status(&mut world, status_call(s("y"), int(i32::MIN))).unwrap();
    let status = |text: &str, colour| FloatyRequest::Status {
        text: text.into(),
        colour,
    };
    assert_eq!(
        world.interface().floaties,
        [
            status("Game saved", 0x00AB_CDEF),
            status("", 0),
            status("x", u32::MAX),
            status("y", 0x8000_0000),
        ]
    );
}

/// DISPLAYSTATUSMESSAGE 0x006623E0: a first cell that is no string fails the command (-639, 0x0066244C) before the
/// layer is called; a second cell that is no int fails it too (-639, the JZ at 0x00662465) and the popped message is
/// not sent.
#[test]
fn display_status_message_0x006623e0_a_cell_of_the_wrong_kind_fails() {
    let mut world = World::default();
    let hero = world.hero();
    assert!(run_status(&mut world, status_call(Op::Const(Value::Object(hero)), int(1))).is_err());
    assert!(run_status(&mut world, status_call(Op::Const(Value::Float(1.0)), int(1))).is_err());
    assert!(run_status(&mut world, status_call(s("a"), s("b"))).is_err());
    assert!(run_status(&mut world, status_call(s("a"), Op::Const(Value::Float(2.0)))).is_err());
    assert!(world.interface().floaties.is_empty());
}

/// DISPLAYSTATUSMESSAGE 0x006623E0 answers a status alone (`XOR EAX,EAX` at 0x00662495): nothing pushed, the stack
/// below the arguments untouched.
#[test]
fn display_status_message_0x006623e0_pushes_nothing() {
    let mut world = World::default();
    let mut ops = vec![int(42)];
    ops.extend(status_call(s("a"), int(1)));
    assert_eq!(run_status(&mut world, ops).unwrap(), [Value::Int(42)]);
    world.interface_mut().hud_closed = true;
    assert_eq!(run_status(&mut world, status_call(s("b"), int(1))).unwrap(), []);
}

/// area_core's POSTLOADEXIT (event 39) shows the area's name by DisplayStatusMessage (0x006623E0) while the loading
/// mode has closed the HUD (`CloseHud` 0x00606CF0): `GUIFloatyLayer::DisplayStatusMessage` (0x0063C260) finds no floaty
/// movie and the line is lost, never shown when the HUD comes back. With the HUD up, or only hidden, the line goes to
/// the layer.
#[test]
fn a_status_line_is_lost_while_the_hud_is_closed() {
    use crate::gui::FloatyRequest;
    const WHITE: i32 = 0x00FF_FFFF; // area_core's colour for the area's name (its PUSH of 16777215 before command 747)
    let status = |world: &mut World| {
        run(
            world,
            vec![int(WHITE), s("The Fade"), action(DISPLAY_STATUS_MESSAGE, 2), Op::Retn],
        );
    };
    let mut world = World::default();
    world.interface_mut().hud_closed = true;
    status(&mut world);
    assert!(world.interface().floaties.is_empty(), "no floaty movie, no line");
    // The HUD shown again: nothing was kept for it, and a new line goes through.
    world.interface_mut().hud_closed = false;
    assert!(world.interface().floaties.is_empty());
    status(&mut world);
    assert_eq!(
        world.interface().floaties,
        [FloatyRequest::Status {
            text: "The Fade".into(),
            colour: WHITE as u32,
        }]
    );
    // BeginTargeting's "Target Required" (0x0070BA30) goes the same way: refused either way, shown only with the HUD
    // up.
    let mut ui = Interface {
        target_required: true,
        hud_closed: true,
        ..Interface::default()
    };
    assert!(ui.refuses_targeting());
    assert!(ui.floaties.is_empty());
    ui.hud_closed = false;
    assert!(ui.refuses_targeting());
    assert_eq!(ui.floaties.len(), 1);
}

/// `GUIFloatyLayer::DisplayStatusMessage` (0x0063C260) with the movie found: one call of two arguments, the text as
/// given and then the colour (PUSH 0x2 at 0x0063C2B6). The Escape menu's `HideHud` (0x00606D50) keeps the movies, so a
/// line shown under it still goes through.
#[test]
fn a_status_line_is_one_call_of_its_text_and_colour() {
    use crate::gui::FloatyRequest;
    let mut ui = Interface::default();
    ui.display_status_message("Lothering", 0x0012_3456);
    assert_eq!(
        ui.floaties,
        [FloatyRequest::Status {
            text: "Lothering".into(),
            colour: 0x0012_3456,
        }]
    );
    let mut hidden = Interface::default();
    hidden.hide_hud();
    hidden.display_status_message("Ostagar", 1);
    assert_eq!(
        hidden.floaties,
        [FloatyRequest::Status {
            text: "Ostagar".into(),
            colour: 1,
        }]
    );
}

/// The colour is read as unsigned (FILD, then FADD 2^32 at 0x0063C2B0 for a set sign bit): a script's -1 reaches the
/// movie as 4294967295, not -1.
#[test]
fn a_status_line_colour_is_unsigned() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    run(
        &mut world,
        vec![
            int(-1),
            s("Red"),
            action(DISPLAY_STATUS_MESSAGE, 2),
            int(i32::MIN),
            s("Half"),
            action(DISPLAY_STATUS_MESSAGE, 2),
            Op::Retn,
        ],
    );
    let colours: Vec<f64> = world
        .interface()
        .floaties
        .iter()
        .map(|r| match r {
            FloatyRequest::Status { colour, .. } => f64::from(*colour),
            other => panic!("not a status line: {other:?}"),
        })
        .collect();
    assert_eq!(colours, [4_294_967_295.0, 2_147_483_648.0]);
}

/// Every display is its own invoke: lines reach the movie in the order shown, the same line twice is two calls.
#[test]
fn status_lines_keep_their_order_and_repeats() {
    use crate::gui::FloatyRequest;
    let mut ui = Interface::default();
    ui.display_status_message("one", 1);
    ui.display_status_message("two", 2);
    ui.display_status_message("one", 1);
    let lines: Vec<(&str, u32)> = ui
        .floaties
        .iter()
        .map(|r| match r {
            FloatyRequest::Status { text, colour } => (text.as_str(), *colour),
            other => panic!("not a status line: {other:?}"),
        })
        .collect();
    assert_eq!(lines, [("one", 1), ("two", 2), ("one", 1)]);
}

/// A world whose current area's list holds da_tint, on, its float Amount at 0.
fn world_with_a_tint() -> World {
    use crate::rendering::frame_effects::effect_file::{EffectFiles, FloatResource, Program};
    struct Tint;
    impl EffectFiles for Tint {
        fn load_effect_file(
            &mut self,
            name: &str,
            _: &mut crate::rendering::frame_target::SharedTargets,
        ) -> Option<Arc<Program>> {
            Some(Arc::new(Program {
                id: name.to_owned(),
                available: true,
                floats: vec![FloatResource {
                    name: "Amount".to_owned(),
                    value: 0.0,
                }],
                ..Program::default()
            }))
        }
    }
    let mut world = World::default();
    let none: &[(String, f32)] = &[];
    world
        .frame_effects_mut()
        .load_area("area", [("da_tint", none)], None, &mut Tint);
    world.frame_effects_mut().set_scene_active("area");
    world
}

fn tint(world: &World) -> (bool, Option<f32>) {
    let effect = world.frame_effects().area_effect("area", "da_tint").expect("da_tint");
    (effect.enabled(), effect.float("Amount"))
}

/// `FB_SETEFFECTRESOURCE` (0x00651880): the effect's name, the resource's name, then the float popped, and the value
/// set before the command returns; a pop that fails (StackPopString 0x00A2F4C0, StackPopFloat 0x00A2F410) fails the
/// command with -639 (0x006518FE), nothing set.
#[test]
fn fb_set_effect_resource_0x00651880_pops_effect_resource_then_value() {
    let mut world = world_with_a_tint();
    let pushed = vec![Op::Const(Value::Float(0.5)), s("Amount"), s("da_tint")];
    assert!(call(&mut world, pushed, FB_SET_EFFECT_RESOURCE, 3).is_ok());
    assert_eq!(tint(&world), (true, Some(0.5)));
    for pushed in [
        vec![Op::Const(Value::Float(0.5)), s("Amount"), int(1)], // the effect no string
        vec![Op::Const(Value::Float(0.5)), int(1), s("da_tint")], // the resource no string
        vec![int(1), s("Amount"), s("da_tint")],                 // the value no float
        vec![s("Amount"), s("da_tint")],                         // the value missing
    ] {
        let mut world = world_with_a_tint();
        assert!(call(&mut world, pushed, FB_SET_EFFECT_RESOURCE, 3).is_err());
        assert_eq!(tint(&world), (true, Some(0.0)));
    }
}

/// Runs `FB_SETEFFECTENABLED` (0x006519B0) over the cells pushed, its two arguments declared: the stack left.
fn run_fb_set_effect_enabled(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    call(world, pushed, FB_SET_EFFECT_ENABLED, 2)
}

/// `FB_SETEFFECTENABLED` (0x006519B0): the effect's name popped first (StackPopString, CALL 0x00A2F4C0 at 0x006519FA),
/// then the int (StackPopInteger, CALL 0x00A2F3C0 at 0x00651A26); any non-zero is on (`CMP` / `SETNZ` at
/// 0x00651A47..0x00651A4C), 0 off, switched before the command returns.
#[test]
fn fb_set_effect_enabled_0x006519b0_pops_the_effect_then_the_flag() {
    let mut world = world_with_a_tint();
    for (flag, on) in [(0, false), (1, true), (0, false), (-1, true), (0, false), (7, true)] {
        assert!(run_fb_set_effect_enabled(&mut world, vec![int(flag), s("da_tint")]).is_ok());
        assert_eq!(tint(&world).0, on, "flag {flag}");
    }
}

/// A name that is no string (`JNZ` at 0x00651A01, 0x00651A14), or a flag that is no int (`JZ` at 0x00651A2D to
/// 0x00651A03), fails the command with -639; nothing is switched.
#[test]
fn fb_set_effect_enabled_0x006519b0_fails_on_a_cell_of_the_wrong_kind() {
    for pushed in [
        vec![int(0), int(1)],
        vec![],
        vec![s("off"), s("da_tint")],
        vec![s("da_tint")],
    ] {
        let mut world = world_with_a_tint();
        assert!(run_fb_set_effect_enabled(&mut world, pushed).is_err());
        assert!(tint(&world).0);
    }
}

/// With both pops taken the command answers 0 (`XOR EAX,EAX` at 0x00651A68) and pushes nothing, whatever the effects
/// hold: the world here has no current list, and a name not found (0x00651A37, 0x00651A45) is passed over.
#[test]
fn fb_set_effect_enabled_0x006519b0_answers_zero_and_pushes_nothing() {
    let mut world = World::default();
    let stack = run_fb_set_effect_enabled(&mut world, vec![int(1), s("da_missing")]).unwrap();
    assert!(stack.is_empty());
}

/// ShowFloatyIcon(oCreature, sIconName), pushed last argument first.
fn floaty_icon_call(creature: Op, icon: Op) -> Vec<Op> {
    vec![icon, creature, action(SHOW_FLOATY_ICON, 2), Op::Retn]
}

/// SHOWFLOATYICON 0x00662DB0: a creature's icon asked of the layer with the name as given (ShowFloatyIcon 0x0063FCF0,
/// called at 0x00662E64), case and spaces kept. It pops the object first (0x00662E02) and the name second (0x00662E26):
/// the arguments swapped fail at the object's pop. It passes an empty name to the layer as any other (no test of the
/// name before 0x00662E64): the layer's call is what removes the creature's icon.
#[test]
fn show_floaty_icon_0x00662db0_asks_the_layer_for_a_creature_s_icon_as_named() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    let foe = world.add(ObjectType::Creature, "foe", "", OBJECT_INVALID, Vec3::ZERO);
    run_status(
        &mut world,
        floaty_icon_call(Op::Const(Value::Object(foe)), s(" Plot Giver ")),
    )
    .unwrap();
    run_status(
        &mut world,
        floaty_icon_call(Op::Const(Value::Object(hero)), s("Merchant")),
    )
    .unwrap();
    assert!(
        run_status(
            &mut world,
            floaty_icon_call(s("PlotGiver"), Op::Const(Value::Object(hero)))
        )
        .is_err()
    );
    run_status(&mut world, floaty_icon_call(Op::Const(Value::Object(hero)), s(""))).unwrap();
    let icon = |creature, icon: &str| FloatyRequest::Icon {
        creature,
        icon: icon.into(),
    };
    assert_eq!(
        world.interface().floaties,
        [icon(foe, " Plot Giver "), icon(hero, "Merchant"), icon(hero, "")]
    );
}

/// SHOWFLOATYICON 0x00662DB0: an object that is not a creature (GetCreatureById null, the JZ at 0x00662E55) asks
/// nothing: a placeable, a store, an unknown id, the invalid object.
#[test]
fn show_floaty_icon_0x00662db0_a_non_creature_asks_nothing() {
    let mut world = World::default();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "", OBJECT_INVALID, Vec3::ZERO);
    for o in [chest, store, 9999, OBJECT_INVALID] {
        run_status(
            &mut world,
            floaty_icon_call(Op::Const(Value::Object(o)), s("PlotGiver")),
        )
        .unwrap();
    }
    assert!(world.interface().floaties.is_empty());
}

/// SHOWFLOATYICON 0x00662DB0: a first cell that is no object fails the command (-639, 0x00662E18), nothing asked; a
/// second cell that is no string fails it too (-639, 0x00662E3C), nothing asked even for a creature.
#[test]
fn show_floaty_icon_0x00662db0_a_cell_of_the_wrong_kind_fails() {
    let mut world = World::default();
    let hero = world.hero();
    let object = Op::Const(Value::Object(hero));
    assert!(run_status(&mut world, floaty_icon_call(int(1), s("PlotGiver"))).is_err());
    assert!(
        run_status(
            &mut world,
            floaty_icon_call(Op::Const(Value::Float(1.0)), s("PlotGiver"))
        )
        .is_err()
    );
    assert!(run_status(&mut world, floaty_icon_call(object.clone(), int(3))).is_err());
    assert!(run_status(&mut world, floaty_icon_call(object.clone(), object)).is_err());
    assert!(world.interface().floaties.is_empty());
}

/// SHOWFLOATYICON 0x00662DB0 answers a status alone (`XOR EAX,EAX` at 0x00662E76): nothing pushed, the cells under its
/// arguments untouched, whether it asks or not.
#[test]
fn show_floaty_icon_0x00662db0_pushes_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", OBJECT_INVALID, Vec3::ZERO);
    for o in [hero, chest] {
        let mut ops = vec![int(42)];
        ops.extend(floaty_icon_call(Op::Const(Value::Object(o)), s("PlotGiver")));
        assert_eq!(run_status(&mut world, ops).unwrap(), [Value::Int(42)]);
    }
}

/// #356: ShowFloatyIcon (0x00662DB0) asks the layer for a creature's icon only; DisplayStatusMessage (0x006623E0) for
/// the status line; SignalDamage (0x00662310) for the arrow, damager first, only between two creatures.
#[test]
fn floaty_requests_queue_for_the_layer() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    let foe = world.add(
        crate::world::state::object::ObjectType::Creature,
        "foe",
        "",
        0,
        Vec3::ZERO,
    );
    let chest = world.add(
        crate::world::state::object::ObjectType::Placeable,
        "chest",
        "",
        0,
        Vec3::ZERO,
    );
    run(
        &mut world,
        vec![
            s("PlotGiver"),
            Op::Const(Value::Object(hero)),
            action(SHOW_FLOATY_ICON, 2),
            s("PlotGiver"),
            Op::Const(Value::Object(chest)),
            action(SHOW_FLOATY_ICON, 2),
            int(255),
            s("Paused"),
            action(DISPLAY_STATUS_MESSAGE, 2),
            Op::Const(Value::Object(hero)),
            Op::Const(Value::Object(foe)),
            action(SIGNAL_DAMAGE, 2),
            Op::Const(Value::Object(hero)),
            Op::Const(Value::Object(chest)),
            action(SIGNAL_DAMAGE, 2),
            Op::Retn,
        ],
    );
    assert_eq!(
        world.interface().floaties,
        [
            FloatyRequest::Icon {
                creature: hero,
                icon: "PlotGiver".into()
            },
            FloatyRequest::Status {
                text: "Paused".into(),
                colour: 255
            },
            FloatyRequest::Damage {
                damager: foe,
                target: hero
            },
        ]
    );
}

/// `DisplayFloatyMessage` (0x00662180) through its message's constructor (0x0064F5D0): the floaty request the script's
/// call yields, the one message the layer takes.
fn floaty_message(world: &mut World, args: &[Value]) -> crate::gui::FloatyRequest {
    let hero = world.hero();
    world.interface_mut().floaties.clear();
    crate::test_support::call(world, hero, DISPLAY_FLOATY_MESSAGE, args);
    assert_eq!(world.interface().floaties.len(), 1, "one message per call");
    world.interface_mut().floaties.pop().unwrap()
}

fn floaty_args(object: u32, text: &str, style: i32, colour: i32, duration: f32) -> [Value; 5] {
    [
        Value::Object(object),
        Value::String(Arc::from(text)),
        Value::Int(style),
        Value::Int(colour),
        Value::Float(duration),
    ]
}

/// The message's constructor (0x0064F5D0) stores each argument as given, none swapped (0x0064F617-0x0064F631): the
/// object (+0x4), a placeable's id as well as a creature's, at 0x0064F617; the text (+0x8) unaltered at 0x0064F61A,
/// case, spaces and the empty string kept; the style (+0x24) at 0x0064F631 with no range test, one past the five styles
/// and a negative one kept; the colour's 32 bits (+0x28) at 0x0064F62E, the high byte kept; the duration (+0x2C) at
/// 0x0064F61F/0x0064F627, zero and negative kept; and distinct values come out where given.
#[test]
fn display_floaty_message_stores_each_argument_as_given() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    let chest = world.add(ObjectType::Placeable, "chest", "", 0, Vec3::ZERO);
    let foe = world.add(ObjectType::Creature, "foe", "", 0, Vec3::ZERO);
    let message = |world: &mut World, args: [Value; 5]| match floaty_message(world, &args) {
        FloatyRequest::Message {
            object,
            text,
            style,
            colour,
            duration,
        } => (object, text, style, colour, duration),
        other => panic!("a message, not {other:?}"),
    };
    for o in [chest, foe] {
        assert_eq!(message(&mut world, floaty_args(o, "x", 0, 1, 1.0)).0, o);
    }
    for t in ["  Mixed Case, punctuation!  ", ""] {
        assert_eq!(message(&mut world, floaty_args(hero, t, 0, 1, 1.0)).1, t);
    }
    for st in [4, 5, -1, 1000] {
        assert_eq!(message(&mut world, floaty_args(hero, "x", st, 1, 1.0)).2, st);
    }
    for c in [0xFF00_00FFu32, 0x8000_0000, 0, 0xFFFF_FFFF] {
        assert_eq!(message(&mut world, floaty_args(hero, "x", 0, c as i32, 1.0)).3, c);
    }
    for d in [0.0f32, -2.5, 3.25] {
        assert_eq!(message(&mut world, floaty_args(hero, "x", 0, 1, d)).4, d);
    }
    assert_eq!(
        floaty_message(&mut world, &floaty_args(foe, "Ouch", 2, 7, 3.0)),
        FloatyRequest::Message {
            object: foe,
            text: "Ouch".into(),
            style: 2,
            colour: 7,
            duration: 3.0,
        }
    );
}

/// `ScriptCommand::DISPLAYFLOATYMESSAGE` (0x00662180): a call of 4 arguments pops no duration (`CMP argc,4 / JLE` at
/// 0x00662258) and sends 0.0 (`FLDZ` 0x006621C0); the value under its arguments stays on the stack, and nothing is
/// pushed.
#[test]
fn display_floaty_message_0x00662180_four_arguments_take_a_duration_of_zero() {
    use crate::gui::FloatyRequest;
    let mut world = World::default();
    let hero = world.hero();
    let (_, stack) = run(
        &mut world,
        vec![
            Op::Const(Value::Float(9.0)),
            int(7),
            int(1),
            s("Hit"),
            Op::Const(Value::Object(hero)),
            action(DISPLAY_FLOATY_MESSAGE, 4),
            Op::Retn,
        ],
    );
    assert_eq!(
        stack,
        [Value::Float(9.0)],
        "the value below is not popped as the duration"
    );
    assert_eq!(
        world.interface().floaties,
        [FloatyRequest::Message {
            object: hero,
            text: "Hit".into(),
            style: 1,
            colour: 7,
            duration: 0.0,
        }]
    );
}

/// 0x00662180 pushes nothing: a full call of 5 leaves only what lay under its arguments (the return at 0x006622EB is
/// the command's, not the script's).
#[test]
fn display_floaty_message_0x00662180_pushes_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let (_, stack) = run(
        &mut world,
        vec![
            int(42),
            Op::Const(Value::Float(2.0)),
            int(3),
            int(0),
            s("x"),
            Op::Const(Value::Object(hero)),
            action(DISPLAY_FLOATY_MESSAGE, 5),
            Op::Retn,
        ],
    );
    assert_eq!(stack, [Value::Int(42)]);
}

/// 0x00662180: a pop that fails (the object 0x006621F4, the string 0x00662217, either int 0x00662242/0x00662256, the
/// duration of a call of 5 0x00662274) fails the command with -639, and no message is sent.
#[test]
fn display_floaty_message_0x00662180_a_failed_pop_fails_the_command_and_sends_nothing() {
    let mut world = World::default();
    let hero = world.hero();
    let good = floaty_args(hero, "x", 0, 1, 1.0);
    for bad in 0..5 {
        let mut args = good.clone();
        // A cell of the wrong type in slot `bad`: an int where the object or the string is, a string elsewhere.
        args[bad] = if bad <= 1 {
            Value::Int(5)
        } else {
            Value::String(Arc::from("no"))
        };
        let pushed = args.iter().rev().cloned().map(Op::Const).collect();
        world.interface_mut().floaties.clear();
        assert!(
            call(&mut world, pushed, DISPLAY_FLOATY_MESSAGE, 5).is_err(),
            "slot {bad}"
        );
        assert!(world.interface().floaties.is_empty(), "slot {bad}");
    }
}
