use crate::gui::script_commands::{CLOUD_COLOUR, CLOUD_COLOUR_FLOATS, FOG_COLOUR, SUN_COLOUR, SUN_COLOUR_FLOATS};
use crate::scripting::commands::names::{RESET_ATMOSPHERE, SET_ATMOSPHERE, SET_ATMOSPHERE_RGB};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value;
use crate::scripting::value::Value::{Float as F, Int as I};
use crate::test_support::world;
use crate::world::World;
use std::sync::Arc;

/// A script command run by the hero, its result kept.
fn run(w: &mut World, command: u16, args: &[Value]) -> Result<(), String> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = w.hero();
    machine
        .run(&script, &mut crate::scripting::delivery::functions(w))
        .map_err(|e| e.to_string())
}

/// With no controlled area the handlers return 0 before the id is examined (JZ at 0x00664A59, 0x00664DD1); with
/// one, an id with no slot fails the script (-640).
#[test]
fn set_atmosphere_0x00664a10_tests_the_area_before_the_parameter() {
    let (mut w, _area) = world();
    w.party_state_mut().selection.put(&[]); // nobody controlled: no area
    for id in [0, 3, 29, 8, 30, -1] {
        assert!(
            run(&mut w, SET_ATMOSPHERE, &[I(id), F(1.0)]).is_ok(),
            "no area (JZ at 0x00664A59): id {id} returns"
        );
    }
    assert!(
        run(&mut w, SET_ATMOSPHERE_RGB, &[I(5), F(1.0), F(1.0), F(1.0)]).is_ok(),
        "no area: a bad id returns"
    );
    assert!(w.interface().atmosphere.is_empty());
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    assert!(run(&mut w, SET_ATMOSPHERE, &[I(8), F(1.0)]).is_err());
    assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(5), F(1.0), F(1.0), F(1.0)]).is_err());
    assert!(run(&mut w, SET_ATMOSPHERE, &[I(3), F(1.0)]).is_ok());
    assert_eq!(w.interface().atmosphere.len(), 1);
}

/// ResetAtmosphere does nothing without a controlled area (JZ at 0x00664E94), and clears the sets with one.
#[test]
fn reset_atmosphere_0x00664e80_needs_an_area() {
    let (mut w, _area) = world();
    let hero = w.hero();
    run(&mut w, SET_ATMOSPHERE, &[I(3), F(1.0)]).unwrap();
    w.party_state_mut().selection.put(&[]); // nobody controlled: no area
    run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
    assert_eq!(w.interface().atmosphere.len(), 1, "kept: no area, nothing reset");
    w.party_state_mut().selection.put(&[hero]);
    run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
    assert!(w.interface().atmosphere.is_empty());
}

/// The ids SETATMOSPHERE's jump table (0x00664A77, table 0x00664CE4) sends to its default, -640 (0x00664CD6).
const NO_FLOAT: [i32; 5] = [8, 19, 20, 21, 23];

/// 0x00664A10: with a controlled area, every id from 0 to 29 the table gives a case stores the float under that id
/// (each case's FSTP, then `XOR EAX, EAX`), and the command succeeds.
#[test]
fn set_atmosphere_0x00664a10_sets_each_float_parameter() {
    let (mut w, _area) = world();
    for id in (0..=29).filter(|id| !NO_FLOAT.contains(id)) {
        let value = id as f32 + 0.25;
        assert!(run(&mut w, SET_ATMOSPHERE, &[I(id), F(value)]).is_ok(), "id {id}");
        let stored = w.interface().atmosphere.iter().find(|(p, _)| *p == id).map(|e| e.1[0]);
        assert_eq!(stored, Some(value), "id {id}");
    }
    assert_eq!(w.interface().atmosphere.len(), 25);
}

/// 0x00664A10: a second set of one id writes the same slot again, so the last value is the one kept; it stores the
/// popped float as it is (FLD, FSTP of a float): no clamp, a negative, a large value and zero kept.
#[test]
fn set_atmosphere_0x00664a10_a_second_set_replaces_the_first_and_stores_the_float_unchecked() {
    let (mut w, _area) = world();
    run(&mut w, SET_ATMOSPHERE, &[I(29), F(1.0)]).unwrap();
    run(&mut w, SET_ATMOSPHERE, &[I(29), F(2.5)]).unwrap();
    let entries: Vec<_> = w.interface().atmosphere.iter().filter(|(p, _)| *p == 29).collect();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].1[0], 2.5);
    for value in [-7.5, 0.0, 12345.0, 1.0e-3] {
        run(&mut w, SET_ATMOSPHERE, &[I(5), F(value)]).unwrap();
        let stored = w.interface().atmosphere.iter().find(|(p, _)| *p == 5).map(|e| e.1[0]);
        assert_eq!(stored, Some(value));
    }
}

/// 0x00664A10: the colour ids, any id above 29 and a negative id (`CMP ECX, 0x1D; JA` at 0x00664A71, unsigned) fail
/// the command with -640 and set nothing.
#[test]
fn set_atmosphere_0x00664a10_an_id_with_no_float_fails_and_sets_nothing() {
    let (mut w, _area) = world();
    for id in NO_FLOAT.into_iter().chain([30, 31, 1000, -1, i32::MIN]) {
        assert!(run(&mut w, SET_ATMOSPHERE, &[I(id), F(1.0)]).is_err(), "id {id}");
    }
    assert!(w.interface().atmosphere.is_empty());
}

/// 0x00664A10: a first cell that is no int (`JNZ` at 0x00664A25 not taken) or a second that is no float (`JZ` at
/// 0x00664A43) fails the command with -639 (0x00664A27), and nothing is set.
#[test]
fn set_atmosphere_0x00664a10_a_bad_cell_fails_the_command() {
    let (mut w, _area) = world();
    assert!(run(&mut w, SET_ATMOSPHERE, &[F(3.0), F(1.0)]).is_err(), "no int first");
    assert!(run(&mut w, SET_ATMOSPHERE, &[I(3), I(1)]).is_err(), "no float second");
    assert!(run(&mut w, SET_ATMOSPHERE, &[I(3), Value::String("x".into())]).is_err());
    assert!(w.interface().atmosphere.is_empty());
}

/// 0x00664A10 pushes nothing (no StackPush call): a cell under the call is all that is left.
#[test]
fn set_atmosphere_0x00664a10_pushes_nothing() {
    let (mut w, _area) = world();
    let hero = w.hero();
    let stack = crate::test_support::call_counted(&mut w, hero, SET_ATMOSPHERE, &[I(3), F(1.0), I(77)], 2);
    assert_eq!(stack, [I(77)]);
}

/// The layout's fog intensity of the fixture's area.
const AREA_FOG_INTENSITY: f32 = 0.125;
/// The layout's fog colour of the fixture's area.
const AREA_FOG_COLOUR: [f32; 3] = [0.5, 0.25, 0.125];

/// The live value of a field of the hero's area's atmosphere, over the fixture's layout.
fn live(w: &World, name: &str, layout: Option<&[f32]>) -> Option<Vec<f32>> {
    let area = crate::game::party::selection::get_controlled_area(w);
    crate::rendering::atmosphere::live_value(name, layout, w.interface().atmosphere_of(area))
}

/// While a script has set a value of the controlled creature's area's atmosphere, that area's sky, clouds and fog
/// shall be drawn from the script's value for that field and from the area's layout for every other; when the
/// script resets the atmosphere, from the layout's alone. [SETATMOSPHERE 0x00664A10: the case table 0x00664CE4;
/// SETATMOSPHERE_RGB 0x00664D60; RESETATMOSPHERE 0x00664E80 with ChunkManager::SetAtmosphere 0x005CFB70; the
/// layout's fields as the chunk manager's load 0x005D00B0 fills the same floats]
#[test]
fn a_scripts_atmosphere_value_stands_over_the_layouts_until_it_is_reset() {
    let (mut w, _area) = world();
    // Id 24 is the fog's intensity (block +0x0C, the layout's AtmoFogIntensity).
    run(&mut w, SET_ATMOSPHERE, &[I(24), F(0.5)]).unwrap();
    rgb(&mut w, FOG_COLOUR, [0.1, 0.2, 0.3]).unwrap();
    assert_eq!(
        live(&w, "AtmoFogIntensity", Some(&[AREA_FOG_INTENSITY])),
        Some(vec![0.5])
    );
    assert_eq!(
        live(&w, "AtmoFogColor", Some(&AREA_FOG_COLOUR)),
        Some(vec![0.1, 0.2, 0.3])
    );
    // A field no script set is the layout's, and one the layout lacks stays lacking.
    assert_eq!(live(&w, "AtmoFogCap", Some(&[0.75])), Some(vec![0.75]));
    assert_eq!(live(&w, "AtmoSunIntensity", None), None);
    // One channel of a colour (id 12, the clouds' green) leaves the layout's other two.
    run(&mut w, SET_ATMOSPHERE, &[I(12), F(0.9)]).unwrap();
    assert_eq!(
        live(&w, "CloudColor", Some(&[0.2, 0.3, 0.4])),
        Some(vec![0.2, 0.9, 0.4])
    );
    run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
    assert_eq!(
        live(&w, "AtmoFogIntensity", Some(&[AREA_FOG_INTENSITY])),
        Some(vec![AREA_FOG_INTENSITY])
    );
    assert_eq!(
        live(&w, "AtmoFogColor", Some(&AREA_FOG_COLOUR)),
        Some(AREA_FOG_COLOUR.to_vec())
    );
}

/// While the controlled creature is in another area than the one a script set the atmosphere of, that other area's
/// atmosphere shall be its own layout's. [the handlers write `area->chunkManager_658->liveAtmosphere`, the
/// controlled creature's area's own block: 0x00664A52-0x00664A5B]
#[test]
fn an_atmosphere_value_is_set_on_the_controlled_creatures_area_alone() {
    let (mut w, _area) = world();
    run(&mut w, SET_ATMOSPHERE, &[I(24), F(0.5)]).unwrap();
    let set_on = crate::game::party::selection::get_controlled_area(&w);
    assert_eq!(set_on, w.interface().atmosphere_area);
    let other = set_on.map(|a| a + 1);
    assert!(w.interface().atmosphere_of(other).is_empty());
    assert_eq!(
        crate::rendering::atmosphere::live_value(
            "AtmoFogIntensity",
            Some(&[AREA_FOG_INTENSITY]),
            w.interface().atmosphere_of(other)
        ),
        Some(vec![AREA_FOG_INTENSITY])
    );
}

/// The stored value of a sky entry, by its id.
fn sky(w: &World, id: i32) -> Option<[f32; 3]> {
    w.interface().atmosphere.iter().find(|(p, _)| *p == id).map(|e| e.1)
}

fn rgb(w: &mut World, id: i32, [r, g, b]: [f32; 3]) -> Result<(), String> {
    run(w, SET_ATMOSPHERE_RGB, &[I(id), F(r), F(g), F(b)])
}

/// SETATMOSPHERE_RGB 0x00664D60, id 20 (0x00664E4C): the three floats go to block +0x28, +0x2C and +0x30,
/// SetAtmosphere's ids 0, 1 and 2, in the order popped; id 21 (0x00664E25): to block +0x68, +0x6C and +0x70,
/// SetAtmosphere's ids 11, 12 and 13.
#[test]
fn set_atmosphere_rgb_0x00664d60_sun_writes_the_floats_of_ids_0_to_2_and_clouds_11_to_13() {
    let (mut w, _area) = world();
    assert!(rgb(&mut w, SUN_COLOUR, [0.1, 0.2, 0.3]).is_ok());
    assert_eq!(SUN_COLOUR_FLOATS, [0, 1, 2]);
    assert_eq!(sky(&w, 0), Some([0.1, 0.0, 0.0]));
    assert_eq!(sky(&w, 1), Some([0.2, 0.0, 0.0]));
    assert_eq!(sky(&w, 2), Some([0.3, 0.0, 0.0]));
    assert_eq!(w.interface().atmosphere.len(), 3);
    let (mut w, _area) = world();
    assert!(rgb(&mut w, CLOUD_COLOUR, [0.4, 0.5, 0.6]).is_ok());
    assert_eq!(CLOUD_COLOUR_FLOATS, [11, 12, 13]);
    assert_eq!(sky(&w, 11), Some([0.4, 0.0, 0.0]));
    assert_eq!(sky(&w, 12), Some([0.5, 0.0, 0.0]));
    assert_eq!(sky(&w, 13), Some([0.6, 0.0, 0.0]));
    assert_eq!(w.interface().atmosphere.len(), 3);
}

/// 0x00664D60 and 0x00664A10 write the same floats: the later write of either command is the value kept.
#[test]
fn set_atmosphere_rgb_0x00664d60_shares_its_floats_with_set_atmosphere() {
    let (mut w, _area) = world();
    rgb(&mut w, SUN_COLOUR, [0.1, 0.2, 0.3]).unwrap();
    run(&mut w, SET_ATMOSPHERE, &[I(1), F(0.9)]).unwrap();
    assert_eq!(
        sky(&w, 1),
        Some([0.9, 0.0, 0.0]),
        "SetAtmosphere after the colour changes its green"
    );
    run(&mut w, SET_ATMOSPHERE, &[I(12), F(0.7)]).unwrap();
    rgb(&mut w, CLOUD_COLOUR, [0.4, 0.5, 0.6]).unwrap();
    assert_eq!(
        sky(&w, 12),
        Some([0.5, 0.0, 0.0]),
        "the colour after SetAtmosphere replaces it"
    );
    assert_eq!(w.interface().atmosphere.len(), 6);
}

/// 0x00664D60, id 23 (0x00664DFF): block +0x00..+0x08, no SetAtmosphere id's: one entry of the three floats, a
/// later set replacing it; a SetAtmosphere write leaves it alone.
#[test]
fn set_atmosphere_rgb_0x00664d60_fog_is_its_own_three_floats() {
    let (mut w, _area) = world();
    assert!(rgb(&mut w, FOG_COLOUR, [0.1, 0.2, 0.3]).is_ok());
    assert_eq!(sky(&w, FOG_COLOUR), Some([0.1, 0.2, 0.3]));
    rgb(&mut w, FOG_COLOUR, [0.7, 0.8, 0.9]).unwrap();
    assert_eq!(sky(&w, FOG_COLOUR), Some([0.7, 0.8, 0.9]));
    run(&mut w, SET_ATMOSPHERE, &[I(0), F(5.0)]).unwrap();
    assert_eq!(sky(&w, FOG_COLOUR), Some([0.7, 0.8, 0.9]));
    assert_eq!(w.interface().atmosphere.len(), 2);
}

/// 0x00664D60: with an area, any id but 20, 21 and 23 returns -640 (0x00664DF4) and sets nothing.
#[test]
fn set_atmosphere_rgb_0x00664d60_any_other_id_fails_and_sets_nothing() {
    let (mut w, _area) = world();
    for id in [22, 19, 24, 0, 1, 11, -1, i32::MIN] {
        assert!(rgb(&mut w, id, [1.0, 1.0, 1.0]).is_err(), "id {id}");
    }
    assert!(w.interface().atmosphere.is_empty());
}

/// 0x00664D60: with no controlled area (`JZ` at 0x00664DD1) any id, a good one included, returns 0 and sets
/// nothing.
#[test]
fn set_atmosphere_rgb_0x00664d60_no_area_sets_nothing() {
    let (mut w, _area) = world();
    w.party_state_mut().selection.put(&[]);
    for id in [SUN_COLOUR, CLOUD_COLOUR, FOG_COLOUR, 22, -1] {
        assert!(rgb(&mut w, id, [1.0, 1.0, 1.0]).is_ok(), "id {id}");
    }
    assert!(w.interface().atmosphere.is_empty());
}

/// 0x00664D60: a first cell that is no int, or any of the three after it that is no float, fails with -639
/// (0x00664D76).
#[test]
fn set_atmosphere_rgb_0x00664d60_a_bad_cell_fails_the_command() {
    let (mut w, _area) = world();
    assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[F(20.0), F(1.0), F(1.0), F(1.0)]).is_err());
    assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(SUN_COLOUR), I(1), F(1.0), F(1.0)]).is_err());
    assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(SUN_COLOUR), F(1.0), I(1), F(1.0)]).is_err());
    assert!(run(&mut w, SET_ATMOSPHERE_RGB, &[I(FOG_COLOUR), F(1.0), F(1.0), I(1)]).is_err());
    assert!(w.interface().atmosphere.is_empty());
}

/// 0x00664D60 pops its four cells (0x00664D6D..0x00664DB4) and pushes nothing: the cell under the call is left. It
/// stores each float as popped (FLD, FSTP at 0x00664DFF..0x00664E5E), with no clamp: values below 0 and above 1 are
/// kept, for the shared floats as for the fog's.
#[test]
fn set_atmosphere_rgb_0x00664d60_stores_unclamped_and_pushes_nothing() {
    let (mut w, _area) = world();
    let hero = w.hero();
    let cells = [I(FOG_COLOUR), F(-2.0), F(300.0), F(0.0), I(77)];
    let stack = crate::test_support::call_counted(&mut w, hero, SET_ATMOSPHERE_RGB, &cells, 4);
    assert_eq!(stack, [I(77)]);
    assert_eq!(sky(&w, FOG_COLOUR), Some([-2.0, 300.0, 0.0]));
    rgb(&mut w, SUN_COLOUR, [-1.5, 255.0, 1.0e9]).unwrap();
    assert_eq!(sky(&w, 0), Some([-1.5, 0.0, 0.0]));
    assert_eq!(sky(&w, 1), Some([255.0, 0.0, 0.0]));
    assert_eq!(sky(&w, 2), Some([1.0e9, 0.0, 0.0]));
    rgb(&mut w, FOG_COLOUR, [-0.25, 2.0, -300.0]).unwrap();
    assert_eq!(sky(&w, FOG_COLOUR), Some([-0.25, 2.0, -300.0]));
}

/// RESETATMOSPHERE 0x00664E80: the live block copied back from the area's own (0x005CFB70): every float
/// SetAtmosphere set and every colour SetAtmosphereRGB set, the fog's included, is undone.
#[test]
fn reset_atmosphere_0x00664e80_undoes_floats_and_colours() {
    let (mut w, _area) = world();
    run(&mut w, SET_ATMOSPHERE, &[I(5), F(1.0)]).unwrap();
    run(&mut w, SET_ATMOSPHERE, &[I(29), F(2.0)]).unwrap();
    rgb(&mut w, SUN_COLOUR, [0.1, 0.2, 0.3]).unwrap();
    rgb(&mut w, CLOUD_COLOUR, [0.4, 0.5, 0.6]).unwrap();
    rgb(&mut w, FOG_COLOUR, [0.7, 0.8, 0.9]).unwrap();
    assert!(run(&mut w, RESET_ATMOSPHERE, &[]).is_ok());
    assert!(w.interface().atmosphere.is_empty(), "{:?}", w.interface().atmosphere);
}

/// 0x00664E80: after a reset the set commands write over the restored block again, each set taken afresh.
#[test]
fn reset_atmosphere_0x00664e80_later_sets_take_again() {
    let (mut w, _area) = world();
    run(&mut w, SET_ATMOSPHERE, &[I(3), F(1.0)]).unwrap();
    run(&mut w, RESET_ATMOSPHERE, &[]).unwrap();
    run(&mut w, SET_ATMOSPHERE, &[I(4), F(2.0)]).unwrap();
    rgb(&mut w, FOG_COLOUR, [0.1, 0.2, 0.3]).unwrap();
    assert_eq!(sky(&w, 3), None, "the reset value is not brought back");
    assert_eq!(sky(&w, 4), Some([2.0, 0.0, 0.0]));
    assert_eq!(sky(&w, FOG_COLOUR), Some([0.1, 0.2, 0.3]));
    assert_eq!(w.interface().atmosphere.len(), 2);
}

/// 0x00664E80 pops nothing and pushes nothing, and answers 0 (`XOR EAX, EAX` at 0x00664EA1) with or without an area
/// and with nothing set: the cells under the call are left as they were.
#[test]
fn reset_atmosphere_0x00664e80_takes_and_leaves_the_stack_alone() {
    let (mut w, _area) = world();
    let hero = w.hero();
    let under = [I(5), F(1.5)];
    let stack = crate::test_support::call_counted(&mut w, hero, RESET_ATMOSPHERE, &under, 0);
    assert_eq!(stack.len(), 2);
    assert!(stack.contains(&I(5)) && stack.contains(&F(1.5)));
    assert!(w.interface().atmosphere.is_empty());
    w.party_state_mut().selection.put(&[]);
    assert!(run(&mut w, RESET_ATMOSPHERE, &[]).is_ok(), "no area: still 0");
}
