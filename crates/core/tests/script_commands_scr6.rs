//! Contracts of script commands read in the exe's InitializeCommands handlers (0x0065F5F0 to 0x00662BB0), through the script
//! machine's public entry point: what each leaves in the world for the host.

mod common;

use paragon_core::script_commands::{
    ADD_TO_PARTY, DISPLAY_PORTRAIT_MESSAGE, DO_AREA_TRANSITION, EFFECT_AREA_OF_EFFECT, GET_PLOT_GUID,
    SAVE_GAME_POST_CAMPAIGN, SET_DEATH_HINT, SET_LOAD_HINT, SET_OBJECT_ACTIVE, SET_PARTY_LEADER,
};
use paragon_core::{Data, EngineData, Functions, Machine, Op, PlotData, Script, Value, World};
use std::sync::Arc;

fn string(text: &str) -> Value {
    Value::String(Arc::from(text))
}

/// A host with one plot and a few hint table rows.
struct Host;

impl Data for Host {
    fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
        let (guid, resref) = ("0123456789ABCDEF0123456789ABCDEF", "plt_test");
        (plot.eq_ignore_ascii_case(resref) || plot == guid).then(|| {
            Arc::new(PlotData {
                guid: guid.into(),
                resref: resref.into(),
                ..PlotData::default()
            })
        })
    }

    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }

    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }

    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }

    fn hint_strref(&self, table: i32, row: i32) -> Option<u32> {
        matches!((table, row), (206, 3) | (205, 7) | (272, 2)).then_some(1000 + row as u32)
    }
}

fn call_with_host(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = Functions::new(w);
    f.data = Some(&Host);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// ScriptCommand::DOAREATRANSITION 0x0065F5F0: the module's areas are asked (0x0065F6F9, `ForScript_DoAreaTransition`); an
/// area the module has is requested with the calling object's id kept (0x0065F6A7, ArrivalPoint+0x7C), the answer 1; any other
/// tag answers 0 and requests nothing.
#[test]
fn do_area_transition_0x0065f5f0_asks_the_module_and_keeps_the_caller() {
    let (mut w, _) = common::world();
    let hero = w.hero();
    let stack = common::call(&mut w, hero, DO_AREA_TRANSITION, &[string("nowhere"), string("start")]);
    assert_eq!(stack, [Value::Int(0)]);
    assert!(w.area_transition.is_none());
    let stack = common::call(&mut w, hero, DO_AREA_TRANSITION, &[string("A"), string("start")]);
    assert_eq!(stack, [Value::Int(1)]);
    assert_eq!(w.area_transition, Some(("A".into(), "start".into())));
    assert_eq!(w.area_transition_caller, hero);
}

/// ScriptCommand::GETPLOTGUID 0x0065FE60: the plot is found by its resref alone, in the case given (0x0065FEFF,
/// `ForScript_GetPlotGUID` 0x0075CB30); a GUID or another case answers "".
#[test]
fn get_plot_guid_0x0065fe60_matches_the_resref_exactly() {
    let (mut w, _) = common::world();
    let guid = "0123456789ABCDEF0123456789ABCDEF";
    assert_eq!(
        call_with_host(&mut w, GET_PLOT_GUID, &[string("plt_test")]),
        [string(guid)]
    );
    assert_eq!(
        call_with_host(&mut w, GET_PLOT_GUID, &[string("PLT_TEST")]),
        [string("")]
    );
    assert_eq!(call_with_host(&mut w, GET_PLOT_GUID, &[string(guid)]), [string("")]);
}

/// ScriptCommand::SETDEATHHINT 0x00660DC0: the row is looked up at the call, the table 205 where one argument is given
/// (0x00660E25); a row not found sets no hint and leaves the earlier one.
#[test]
fn set_death_hint_0x00660dc0_resolves_at_the_call_and_keeps_the_last_found() {
    let (mut w, _) = common::world();
    call_with_host(&mut w, SET_DEATH_HINT, &[Value::Int(7)]);
    assert_eq!(w.interface.death_hint, Some(1007));
    call_with_host(&mut w, SET_DEATH_HINT, &[Value::Int(2), Value::Int(272)]);
    assert_eq!(w.interface.death_hint, Some(1002));
    call_with_host(&mut w, SET_DEATH_HINT, &[Value::Int(99), Value::Int(272)]);
    assert_eq!(w.interface.death_hint, Some(1002));
}

/// ScriptCommand::SETLOADHINT 0x00660EE0: as the death hint, resolved at the call; a lookup that fails leaves the earlier
/// hint (0x00660F8A, 0x00660FA6: returns before `ForScript_SetLoadHint`).
#[test]
fn set_load_hint_0x00660ee0_keeps_the_hint_a_failed_lookup_would_replace() {
    let (mut w, _) = common::world();
    call_with_host(&mut w, SET_LOAD_HINT, &[Value::Int(3), Value::Int(206)]);
    assert_eq!(w.interface.load_hint, Some(1003));
    call_with_host(&mut w, SET_LOAD_HINT, &[Value::Int(4), Value::Int(206)]);
    assert_eq!(w.interface.load_hint, Some(1003));
}

/// ScriptCommand::SAVEGAMEPOSTCAMPAIGN 0x00660BE0: pops nothing and sends the save proxy a SaveGameMessage of kind 3, which
/// the host takes once.
#[test]
fn save_game_post_campaign_0x00660be0_asks_the_host_for_the_kind_3_save_once() {
    let (mut w, _) = common::world();
    let hero = w.hero();
    assert!(common::call(&mut w, hero, SAVE_GAME_POST_CAMPAIGN, &[]).is_empty());
    assert!(paragon_core::take_post_campaign_save(&mut w));
    assert!(!paragon_core::take_post_campaign_save(&mut w));
}

/// ScriptCommand::DISPLAYPORTRAITMESSAGE 0x00661F40: an InvokeCallbackMessage for the Portraits movie, its argument
/// "<object id> <colour> <text>" (0x00662050).
#[test]
fn display_portrait_message_0x00661f40_calls_the_portraits_movie() {
    let (mut w, _) = common::world();
    let hero = w.hero();
    common::call(
        &mut w,
        hero,
        DISPLAY_PORTRAIT_MESSAGE,
        &[Value::Object(hero), string("Hello"), Value::Int(5)],
    );
    let call = &w.interface.movie_calls[0];
    assert_eq!(
        (call.movie.as_str(), call.object.as_str(), call.method.as_str()),
        ("portraits", "SharedLibrary.Portrait", "DisplayPortraitMessage")
    );
    assert_eq!(call.argument, Some(format!("{hero} 5 Hello")));
}

/// ScriptCommand::SETACTIVE 0x006618B0: deactivating an active creature with an animation queues a PlayAnimation command and
/// marks the deactivation pending and the creature non-interactive (0x00661AA8); it is inactive only when that command ends.
/// A plain deactivation goes at once.
#[test]
fn set_active_0x006618b0_queues_the_animated_deactivation() {
    let (mut w, area) = common::world();
    let hero = w.hero();
    let c = common::creature(&mut w, area, 1, [0.0; 3]);
    w.get_mut(c).unwrap().active = true;
    common::call(
        &mut w,
        hero,
        SET_OBJECT_ACTIVE,
        &[Value::Object(c), Value::Int(0), Value::Int(5), Value::Int(0)],
    );
    let o = w.get(c).unwrap();
    assert!(o.deactivating && o.active);
    assert_eq!(o.state.get("interactive"), Some(&0));
    assert_eq!(o.commands.front().map(|x| x.kind), Some(paragon_core::PLAY_ANIMATION));
    assert!(!o.is_active());
    let d = common::creature(&mut w, area, 1, [0.0; 3]);
    w.get_mut(d).unwrap().active = true;
    common::call(
        &mut w,
        hero,
        SET_OBJECT_ACTIVE,
        &[Value::Object(d), Value::Int(0), Value::Int(0), Value::Int(0)],
    );
    assert!(!w.get(d).unwrap().active);
}

/// ScriptCommand::EFFECTAREAOFEFFECT 0x00662610: the script's name is lower-cased before its ".ncs" is cut (0x0066271C); the
/// third argument is popped for more than two arguments alone (0x006626CC); the creator is the caller where it is an object
/// (0x006627B9).
#[test]
fn effect_area_of_effect_0x00662610_lowercases_the_script_and_takes_two_arguments() {
    let (mut w, _) = common::world();
    let hero = w.hero();
    let stack = common::call(
        &mut w,
        hero,
        EFFECT_AREA_OF_EFFECT,
        &[Value::Int(3), Value::Resource("My_Script.NCS".into())],
    );
    let Some(Value::Engine(e)) = stack.first() else {
        panic!("{stack:?}")
    };
    let Some(EngineData::Effect(effect)) = w.engine(e.id) else {
        panic!("no effect")
    };
    assert_eq!(effect.strings, ["my_script"]);
    assert_eq!(effect.creator, hero);
}

/// ScriptCommand::SETPARTYLEADER 0x00661320: the leader is moved to the head of the active party's stored list at the call
/// (ForScript_SetPartyLeader 0x00636180, 0x00636216), where it is in it and not first; the order then stays, as it was left
/// (the talk table's gender, 0x0066135A, follows the new leader).
#[test]
fn set_party_leader_0x00661320_reorders_the_active_party_once() {
    let (mut w, area) = common::world();
    let hero = w.hero();
    let a = common::creature(&mut w, area, 1, [0.0; 3]);
    let b = common::creature(&mut w, area, 1, [0.0; 3]);
    for c in [a, b] {
        common::call(&mut w, hero, ADD_TO_PARTY, &[Value::Object(c), Value::Object(hero)]);
    }
    assert_eq!(paragon_core::members_in_order(&w), [hero, a, b]);
    common::call(&mut w, hero, SET_PARTY_LEADER, &[Value::Object(a)]);
    common::call(&mut w, hero, SET_PARTY_LEADER, &[Value::Object(b)]);
    // A stays where B's move left it, second: the order is stored, not rebuilt from the leader.
    assert_eq!(paragon_core::members_in_order(&w), [b, a, hero]);
}
