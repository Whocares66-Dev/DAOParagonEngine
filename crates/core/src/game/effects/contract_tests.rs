//! The effects area's contract, asked at its boundary: the ten properties of the area's page (the effects as the exe has
//! them, GOG 1.05), each in the page's own order. A test applies and removes effects as a script does (the script
//! commands), runs the holder's update as its object's update does (`SEffectsHolder::UpdateEffects` 0x007A1800,
//! [`super::age::age_effects`]), writes a creature's health as its stats do (`OnHealthChanged` 0x006BC4B0), and reads what a
//! script, the holder's own event script, or the host is given. None reads a helper's internals. Where today's code does
//! not do what the exe does, the test asserts the exe's behaviour and is ignored with what must change.
//!
//! The holders' event script is the one of the area's other tests ([`super::tests::table`]): "keeper" prints its event's
//! type, the event's effect's type, integer 0 and id, and whether its object has any effect; "rejecter" then marks the
//! effect invalid.

use std::sync::Arc;

use super::animation::top_animation_effect;
use super::death::TYPE_SIMULATE_DEATH;
use super::tests::table;
use super::{
    DURATION_DEATH, DURATION_INNATE, DURATION_INSTANT, DURATION_PERMANENT, DURATION_TEMPORARY, EffectData, TYPE_DAMAGE,
    TYPE_UPKEEP, held_pictures,
};
use crate::game::commands::EXECUTE_EFFECT;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    APPLY_EFFECT_VISUAL_EFFECT, EFFECT, ENGINE_APPLY_EFFECT_ON_OBJECT, GET_CURRENT_EVENT, GET_EFFECT_ID, GET_EFFECTS,
    GET_EFFECTS_FLAGS, GET_EVENT_CREATOR, GET_HAS_EFFECTS, PRINT_OBJECT, REMOVE_ALL_EFFECTS, REMOVE_EFFECT,
    REMOVE_EFFECTS_BY_PARAMETERS, SET_EFFECT_ENGINE_FLOAT, SET_EFFECT_ENGINE_INTEGER, SET_EFFECT_FLAGS,
    SET_EFFECT_FLOAT, SET_EFFECT_INTEGER,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{ANY, Clips, Fixture, TableRows, Tables, creature, world};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The death effect's type (`EFFECT_TYPE_DEATH`), the camera shake's, the two movement rates' and the alpha's.
const TYPE_DEATH: i32 = 7;
const TYPE_CAMERA_SHAKE: i32 = 6;
const TYPE_MOVEMENT_RATE: i32 = 9;
const TYPE_MOVEMENT_RATE_DEBUFF: i32 = 11;
const TYPE_ALPHA: i32 = 10;
/// A duration type the removals spare beside the innate and the death one (4).
const DURATION_4: i32 = 4;
/// The events' numbers as the holder's script prints them.
const APPLY_EFFECT: &str = "33";
const REMOVE_EFFECT_EVENT: &str = "34";
/// A scripted type of these tests, with a row in [`SHOWN`], and the row of its visual.
const SCRIPTED: i32 = 1500;
const VISUAL: i32 = 77;
/// effects.gda (136): the scripted type's animation, its priority and its flags.
const SHOWN_FLAGS: i32 = 0x10;
const SHOWN: Tables = Tables {
    ints: &[
        (136, "Priority", SCRIPTED, 5),
        (136, "Animation", SCRIPTED, 300),
        (136, "Flags", SCRIPTED, SHOWN_FLAGS),
    ],
    ..Tables::NONE
};

/// A world and a creature in it whose event script is `script`.
fn holder(script: &str) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().script = script.into();
    (w, c)
}

/// One script command run by `caller` with the holders' scripts and `data` at hand: what it left on the stack, and what
/// the scripts it ran printed.
fn cmd(w: &mut World, data: Option<&dyn Data>, caller: u32, command: u16, args: &[Value]) -> (Vec<Value>, Vec<String>) {
    cmd_with(w, data, caller, command, args, &mut table())
}

/// [`cmd`] with the holders' scripts a test gives.
fn cmd_with(
    w: &mut World,
    data: Option<&dyn Data>,
    caller: u32,
    command: u16,
    args: &[Value],
    scripts: &mut dyn Scripts,
) -> (Vec<Value>, Vec<String>) {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("contract", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = Functions::new(w);
    f.scripts = Some(scripts);
    f.data = data;
    machine.run(&script, &mut f).unwrap();
    (machine.stack().to_vec(), std::mem::take(&mut f.log))
}

/// `Effect(kind)`.
fn made(w: &mut World, data: Option<&dyn Data>, caller: u32, kind: i32) -> Value {
    cmd(w, data, caller, EFFECT, &[Value::Int(kind)]).0.remove(0)
}

/// One of the effect's setters that take an index (`SetEffectInteger`, `SetEffectFloat`, `SetEffectEngineInteger`,
/// `SetEffectEngineFloat`): the effect with the value set.
fn set(w: &mut World, caller: u32, setter: u16, effect: Value, index: i32, value: Value) -> Value {
    cmd(w, None, caller, setter, &[effect, Value::Int(index), value])
        .0
        .remove(0)
}

/// `ApplyEffectOnObject(duration type, effect, target, duration, creator, ability 0)` by `caller`, its creator: what the
/// scripts printed before the command returned.
fn apply(
    w: &mut World,
    data: Option<&dyn Data>,
    caller: u32,
    target: u32,
    effect: Value,
    duration_type: i32,
    duration: f32,
) -> Vec<String> {
    let args = [
        Value::Int(duration_type),
        effect,
        Value::Object(target),
        Value::Float(duration),
        Value::Object(caller),
        Value::Int(0),
    ];
    cmd(w, data, caller, ENGINE_APPLY_EFFECT_ON_OBJECT, &args).1
}

/// `Effect(kind)` applied to `target` by itself with integer 0 set to 42: what the scripts printed.
fn apply_kind(
    w: &mut World,
    data: Option<&dyn Data>,
    target: u32,
    kind: i32,
    duration_type: i32,
    duration: f32,
) -> Vec<String> {
    let e = made(w, data, target, kind);
    let e = set(w, target, SET_EFFECT_INTEGER, e, 0, Value::Int(42));
    apply(w, data, target, target, e, duration_type, duration)
}

/// `GetEffects(o)` with every filter open: the effects a script is given.
fn get_effects(w: &mut World, o: u32) -> Vec<Value> {
    let args = [
        Value::Object(o),
        Value::Int(0),
        Value::Int(0),
        Value::Object(OBJECT_INVALID),
        Value::Int(0),
        Value::Int(-1),
    ];
    match &cmd(w, None, o, GET_EFFECTS, &args).0[..] {
        [Value::Array(_, held)] => held.to_vec(),
        other => panic!("{other:?}"),
    }
}

/// `GetHasEffects(o)` of any type and ability.
fn has_effects(w: &mut World, o: u32) -> bool {
    let (stack, _) = cmd(
        w,
        None,
        o,
        GET_HAS_EFFECTS,
        &[Value::Object(o), Value::Int(0), Value::Int(0)],
    );
    matches!(stack[..], [Value::Int(1)])
}

/// `GetEffectsFlags(o)`.
fn flags(w: &mut World, data: Option<&dyn Data>, o: u32) -> i32 {
    match cmd(w, data, o, GET_EFFECTS_FLAGS, &[Value::Object(o)]).0[..] {
        [Value::Int(flags)] => flags,
        ref other => panic!("{other:?}"),
    }
}

/// `RemoveEffectsByParameters(o, kind, any ability, any creator)`: what the scripts printed.
fn remove_kind(w: &mut World, o: u32, kind: i32) -> Vec<String> {
    let args = [
        Value::Object(o),
        Value::Int(kind),
        Value::Int(0),
        Value::Object(OBJECT_INVALID),
    ];
    cmd(w, None, o, REMOVE_EFFECTS_BY_PARAMETERS, &args).1
}

/// `RemoveEffect(o, effect)` for one of [`get_effects`]' handles.
fn remove_handle(w: &mut World, o: u32, effect: Value) -> Vec<String> {
    cmd(w, None, o, REMOVE_EFFECT, &[Value::Object(o), effect]).1
}

/// The holder's update of its effects, as its object's update runs it: what the scripts printed.
fn update(w: &mut World, data: Option<&dyn Data>, holder: u32) -> Vec<String> {
    let mut scripts = table();
    let mut f = Functions::new(w);
    f.scripts = Some(&mut scripts);
    f.data = data;
    super::age::age_effects(&mut f, holder);
    std::mem::take(&mut f.log)
}

/// What the host runs of the holders' requests (the applies and removals of a holder made active, inactive or placed):
/// what the scripts printed.
fn requested(w: &mut World, data: Option<&dyn Data>) -> Vec<String> {
    let mut scripts = table();
    let mut f = Functions::new(w);
    f.scripts = Some(&mut scripts);
    f.data = data;
    super::apply_requested_effects(&mut f);
    std::mem::take(&mut f.log)
}

/// The holder's list as it stands: each effect's type and whether it is invalid.
fn listed(w: &World, o: u32) -> Vec<(i32, bool)> {
    w.get(o).unwrap().effects.iter().map(|e| (e.kind, e.invalid)).collect()
}

/// Whether the holder has the command that plays its top effect's animation, current or queued (the holder's slot 7,
/// `QueueExecuteEffect` 0x00695F20).
fn animation_queued(w: &World, o: u32) -> bool {
    let o = w.get(o).unwrap();
    o.current
        .iter()
        .chain(o.commands.iter())
        .any(|c| c.kind == EXECUTE_EFFECT)
}

/// The creature's health written to `value` by a writer that tells it (`CCCreatureStats::SetCurrent` 0x0071B320 into
/// `CCCreature::OnHealthChanged` 0x006BC4B0, which calls the holder's slots 20 and 21): what the scripts printed.
fn write_health(w: &mut World, c: u32, value: f32) -> Vec<String> {
    use crate::game::combat::HEALTH;
    use crate::world::properties::CURRENT;
    let old = w
        .get(c)
        .unwrap()
        .properties
        .get(&(HEALTH, CURRENT))
        .copied()
        .unwrap_or(0.0);
    w.get_mut(c).unwrap().properties.insert((HEALTH, CURRENT), value);
    let mut scripts = table();
    let mut f = Functions::new(w);
    f.scripts = Some(&mut scripts);
    f.notify_property_changed(c, HEALTH, old, true);
    std::mem::take(&mut f.log)
}

/// The type of the effect that owns the holder's animation: the list's top (`EffectList` +0x10).
fn top(w: &World, o: u32) -> Option<i32> {
    top_animation_effect(w.get(o).unwrap()).map(|e| e.kind)
}

/// `ApplyEffectVisualEffect(creator, target, row, duration type, duration 0, ability 0)` on `c` by itself: a visual effect
/// of any duration type, the innate one (5) too, which `ApplyEffectOnObject` cannot make (`CGameEffect::Prepare` 0x0065C760
/// keeps the types 1 to 4 and 6 and makes any other permanent).
fn apply_visual(w: &mut World, c: u32, row: i32, duration_type: i32) {
    let args = [
        Value::Object(c),
        Value::Object(c),
        Value::Int(row),
        Value::Int(duration_type),
        Value::Float(0.0),
        Value::Int(0),
    ];
    cmd(w, None, c, APPLY_EFFECT_VISUAL_EFFECT, &args);
}

/// The valid death-duration effects listed on `c`.
fn deaths(w: &World, c: u32) -> usize {
    w.get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| e.duration_type == DURATION_DEATH && !e.invalid)
        .count()
}

/// Property 1, its first sentence: a script applies an effect of a type with no engine handler to a notifying holder; the
/// holder's script runs EVENT_TYPE_APPLY_EFFECT (33) before the command returns, with the effect as the event's effect,
/// and the effect is not yet in the holder's list during it (`RaiseApplyEffect` 0x0079FE90; `EffectsManager::AddEffect`
/// 0x007A1920 calls `ApplyEffect` at 0x007A19DD and `EffectList::AddEffect` after it, at 0x007A19FA).
#[test]
fn p1_a_scripted_type_runs_apply_effect_before_the_command_returns_with_the_effect_not_yet_listed() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(TYPE_DAMAGE, false)],
        "listed once the command returned"
    );
    let id = w.get(c).unwrap().effects[0].id.to_string();
    // The event's type; the event's effect's type, integer 0 and id; GetHasEffects on the holder during the event.
    assert_eq!(log, [APPLY_EFFECT, "1013", "42", id.as_str(), "0"]);
}

/// Property 1, its second sentence: types 1, 2, 4 to 6 and 8 to 11 raise no event (the handler table of
/// `EffectsManager::InitHandlerTables` 0x007A1820, `ApplyEffect` 0x007A0E30 answering with the handler's result); type 7
/// raises it from its handler (`ApplyDeathEffectHandler` 0x007A12E0).
#[test]
fn p1_the_engines_types_raise_no_event_and_the_death_raises_its_own() {
    for kind in [1, 2, 4, 5, 6, 8, 9, 10, 11] {
        let (mut w, c) = holder("keeper");
        let log = apply_kind(&mut w, None, c, kind, DURATION_TEMPORARY, 5.0);
        assert!(log.is_empty(), "type {kind}: {log:?}");
        assert_eq!(w.get(c).unwrap().effects.len(), 1, "type {kind} is listed");
    }
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"]);
}

/// Property 2, the script's refusal: the event's script marks the effect invalid; the effect has no visual and no
/// animation (`GetEffectVisualRow` 0x0079FC10 reads a valid effect alone), is passed over by GetEffects, GetHasEffects
/// (`CollectMatchingEffects` 0x00A64950) and the flags (0x00A646E0), and leaves the list at the holder's next update with no
/// REMOVE_EFFECT (`AgeEffect` 0x007A0B10 answers 1 at its head for an invalid effect). The same effect on a holder whose
/// script lets it stand has each of them, so the absence is the refusal's.
#[test]
fn p2_an_effect_its_script_marks_invalid_shows_nothing_is_passed_over_and_goes_silently() {
    let shown = |script: &str| {
        let (mut w, c) = holder(script);
        let e = made(&mut w, Some(&SHOWN), c, SCRIPTED);
        let e = set(&mut w, c, SET_EFFECT_ENGINE_INTEGER, e, 2, Value::Int(VISUAL));
        let log = apply(&mut w, Some(&SHOWN), c, c, e, DURATION_PERMANENT, 0.0);
        assert_eq!(log[0], APPLY_EFFECT);
        (w, c)
    };
    let (mut w, c) = shown("keeper");
    assert_eq!(w.applied_visuals.len(), 1, "a standing effect's visual is made");
    assert!(animation_queued(&w, c) && top(&w, c).is_some());
    assert_eq!(get_effects(&mut w, c).len(), 1);
    assert!(has_effects(&mut w, c));
    assert_eq!(flags(&mut w, Some(&SHOWN), c), SHOWN_FLAGS);

    let (mut w, c) = shown("rejecter");
    assert!(
        w.applied_visuals.is_empty() && held_pictures(&w, c).is_empty(),
        "no visual"
    );
    assert!(!animation_queued(&w, c) && top(&w, c).is_none(), "no animation");
    assert!(get_effects(&mut w, c).is_empty());
    assert!(!has_effects(&mut w, c));
    assert_eq!(flags(&mut w, Some(&SHOWN), c), 0);
    assert_eq!(listed(&w, c), [(SCRIPTED, true)], "listed, invalid, until the update");
    assert!(update(&mut w, Some(&SHOWN), c).is_empty(), "no REMOVE_EFFECT");
    assert!(w.get(c).unwrap().effects.is_empty());
}

/// Property 2, the apply's refusal: an effect the apply refuses (a camera shake that is not temporary,
/// `ApplyCameraShake` 0x0079F300 answering 1, so `AddEffect` 0x007A1920 lists it invalid) is passed over the same way and
/// leaves at the holder's next update with no event.
#[test]
fn p2_an_effect_the_apply_refuses_is_passed_over_and_goes_silently() {
    let (mut w, c) = holder("keeper");
    let e = made(&mut w, None, c, TYPE_CAMERA_SHAKE);
    let e = cmd(&mut w, None, c, SET_EFFECT_FLAGS, &[e, Value::Int(SHOWN_FLAGS)])
        .0
        .remove(0);
    let log = apply(&mut w, None, c, c, e, DURATION_PERMANENT, 0.0);
    assert!(log.is_empty());
    assert_eq!(listed(&w, c), [(TYPE_CAMERA_SHAKE, true)]);
    assert!(w.camera_shakes.is_empty(), "the refused shake shakes nothing");
    assert!(get_effects(&mut w, c).is_empty());
    assert!(!has_effects(&mut w, c));
    assert_eq!(flags(&mut w, None, c), 0);
    assert!(update(&mut w, None, c).is_empty(), "no REMOVE_EFFECT");
    assert!(w.get(c).unwrap().effects.is_empty());
}

/// Property 3: a temporary effect of duration D ends at the first of its holder's updates at which the time added since
/// it started reaches D (`AgeEffect` 0x007A0B10 adding the timer's step, `CGameEffect::AddElapsed` 0x0079F2A0). Its end
/// runs EVENT_TYPE_REMOVE_EFFECT (34) with the effect already invalid, for a type with no remove handler (`EndEffect`
/// 0x007A0A90 sets the invalid word before `RemoveEffect`; `RaiseRemoveEffect` 0x007A0840), and the effect is gone from the
/// list when that update returns (the answer 1 at 0x007A0BF6).
#[test]
fn p3_a_temporary_effect_ends_with_remove_effect_at_the_update_that_reaches_its_duration() {
    let (mut w, c) = holder("keeper");
    w.now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    let id = w.get(c).unwrap().effects[0].id.to_string();
    w.now = 14.9;
    assert!(update(&mut w, None, c).is_empty(), "short of its duration");
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    w.now = 15.0;
    // REMOVE_EFFECT with the effect as its effect; GetHasEffects passes over it: it is invalid already.
    assert_eq!(
        update(&mut w, None, c),
        [REMOVE_EFFECT_EVENT, "1013", "42", id.as_str(), "0"]
    );
    assert!(w.get(c).unwrap().effects.is_empty(), "gone when that update returns");
}

/// Property 3, the clock: the time is the holder's own timer's (slot 11, the timer's +8), not the world's. A holder made
/// inactive has no update and its timer takes no step (`CCObject::SetActive` 0x00698CD0 sets the timer again on each change),
/// so ten seconds of the world's frames add nothing to its effect; made active again, the effect ends after its own five.
#[test]
fn p3_the_time_a_temporary_effect_counts_is_its_holders_not_the_worlds() {
    let (mut w, c) = holder("keeper");
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    w.set_active(c, false);
    assert!(requested(&mut w, None).is_empty());
    // Ten seconds of the world's clock, the holder inactive.
    w.now = 10.0;
    w.set_active(c, true);
    assert!(requested(&mut w, None).is_empty());
    assert!(
        update(&mut w, None, c).is_empty(),
        "the world's ten seconds are not the holder's"
    );
    w.now = 14.9;
    assert!(update(&mut w, None, c).is_empty());
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    w.now = 15.0;
    assert_eq!(update(&mut w, None, c)[0], REMOVE_EFFECT_EVENT);
    assert!(w.get(c).unwrap().effects.is_empty());
}

/// Property 3, the clock, for a holder that is no creature: a placeable's effects count by the placeable's own timer
/// (`CCPlaceable::Update` 0x0074DA40 updates it before its effects), which `CCObject::SetActive` 0x00698CD0 sets again at
/// each change of the active byte (0x00698E17). Ten seconds spent inactive add nothing to its effect; active again, the
/// effect ends after its own five.
#[test]
fn p3_an_inactive_placeables_effect_counts_none_of_the_worlds_time() {
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
    w.get_mut(p).unwrap().active = true;
    w.get_mut(p).unwrap().script = "keeper".into();
    update(&mut w, None, p);
    apply_kind(&mut w, None, p, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    w.set_active(p, false);
    assert!(requested(&mut w, None).is_empty());
    w.now = 10.0;
    assert!(
        update(&mut w, None, p).is_empty(),
        "an inactive placeable has no update"
    );
    w.set_active(p, true);
    assert!(requested(&mut w, None).is_empty());
    assert!(
        update(&mut w, None, p).is_empty(),
        "the world's ten seconds are not the placeable's"
    );
    w.now = 14.9;
    assert!(update(&mut w, None, p).is_empty());
    assert_eq!(listed(&w, p), [(TYPE_DAMAGE, false)]);
    w.now = 15.0;
    assert_eq!(update(&mut w, None, p)[0], REMOVE_EFFECT_EVENT);
    assert!(w.get(p).unwrap().effects.is_empty());
}

/// Property 4, its first half: an instant effect is listed and valid until the holder's next update and dropped there
/// without an event (`AgeEffect` 0x007A0B10: started, then the answer 1 for duration type 1).
#[test]
fn p4_an_instant_effect_is_listed_until_the_holders_next_update_and_dropped_without_an_event() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
    assert_eq!(log[0], APPLY_EFFECT);
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    assert_eq!(get_effects(&mut w, c).len(), 1, "valid: a script is given it");
    assert!(update(&mut w, None, c).is_empty(), "no REMOVE_EFFECT");
    assert!(w.get(c).unwrap().effects.is_empty());
}

/// Property 4, its second half: an instant effect with an animation of priority above 0 becomes temporary for the clip's
/// length, and a second of the same type meanwhile is refused (`ApplyEffect` 0x007A0E30, the test at 0x007A120D).
#[test]
fn p4_an_instant_effect_with_an_animation_is_temporary_for_its_clip_and_refuses_a_second() {
    const KNOCKDOWN: i32 = 1014;
    const CLIP: f32 = 1.5;
    let data = Fixture::default()
        .tables(
            TableRows::default()
                .int(136, "Priority", KNOCKDOWN, 981)
                .int(136, "Animation", KNOCKDOWN, 148),
        )
        .clips(Clips::default().length(ANY, 148, CLIP));
    let (mut w, c) = holder("keeper");
    w.now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    assert_eq!(listed(&w, c), [(KNOCKDOWN, false)]);
    // A second of the type while the first stands: refused, listed invalid, no script given it.
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    assert_eq!(listed(&w, c), [(KNOCKDOWN, false), (KNOCKDOWN, true)]);
    assert_eq!(get_effects(&mut w, c).len(), 1);
    // Not dropped as an instant effect is: it stands for the clip's length, then ends as a temporary one does.
    w.now = 10.0 + f64::from(CLIP) - 0.1;
    update(&mut w, Some(&data), c);
    assert_eq!(
        listed(&w, c),
        [(KNOCKDOWN, false)],
        "the refused one dropped, the first standing"
    );
    w.now = 10.0 + f64::from(CLIP);
    assert_eq!(update(&mut w, Some(&data), c)[0], REMOVE_EFFECT_EVENT);
    assert!(w.get(c).unwrap().effects.is_empty());
}

/// Property 5, what stays: RemoveEffect, RemoveAllEffects and a removal by filter leave the effects of duration types 4,
/// 5 and 6 (`EffectsHolder::RemoveMatchingEffects` 0x007A0C90 adds the three `DurationTypeIs` rejections).
#[test]
fn p5_removals_spare_the_duration_types_4_5_and_6() {
    for removal in ["RemoveEffectsByParameters", "RemoveAllEffects", "RemoveEffect"] {
        let (mut w, c) = holder("");
        for duration_type in [DURATION_PERMANENT, DURATION_4] {
            apply_kind(&mut w, None, c, TYPE_DAMAGE, duration_type, 0.0);
        }
        apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
        apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
        match removal {
            "RemoveEffectsByParameters" => {
                remove_kind(&mut w, c, 0);
            }
            "RemoveAllEffects" => {
                let args = [Value::Object(c), Value::Int(0), Value::Int(0)];
                cmd(&mut w, None, c, REMOVE_ALL_EFFECTS, &args);
            }
            _ => {
                for handle in get_effects(&mut w, c) {
                    remove_handle(&mut w, c, handle);
                }
            }
        }
        let left: Vec<i32> = w
            .get(c)
            .unwrap()
            .effects
            .iter()
            .filter(|e| !e.invalid)
            .map(|e| e.duration_type)
            .collect();
        assert_eq!(left, [DURATION_4, DURATION_INNATE, DURATION_DEATH], "{removal}");
    }
}

/// Property 5, the death: a death effect goes only by the creature's health rising (`RemoveDeathEffects` 0x007A0D30,
/// the holder's slot 21, from `OnHealthChanged` 0x006BC4B0).
#[test]
fn p5_a_death_effect_goes_only_by_the_creatures_health_rising() {
    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    write_health(&mut w, c, 0.0);
    assert_eq!(deaths(&w, c), 1, "health reaching 0 adds the death effect");
    remove_kind(&mut w, c, 0);
    remove_kind(&mut w, c, TYPE_DEATH);
    for handle in get_effects(&mut w, c) {
        remove_handle(&mut w, c, handle);
    }
    assert_eq!(deaths(&w, c), 1, "no removal takes it");
    write_health(&mut w, c, 20.0);
    assert_eq!(deaths(&w, c), 0);
}

/// Property 5, the end: each other valid match is ended: invalid from the start of its REMOVE_EFFECT on, passed over by
/// every query, and still in the list until the holder's next update (`EndEffect` 0x007A0A90 answering 3; every remove the
/// exe installs answers 1, so every valid match ends).
#[test]
fn p5_an_ended_effect_is_invalid_through_its_remove_effect_and_listed_until_the_holders_update() {
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    let id = w.get(c).unwrap().effects[0].id.to_string();
    // REMOVE_EFFECT with the effect as its effect; GetHasEffects during it passes over the effect.
    assert_eq!(
        remove_kind(&mut w, c, TYPE_DAMAGE),
        [REMOVE_EFFECT_EVENT, "1013", "42", id.as_str(), "0"]
    );
    assert!(get_effects(&mut w, c).is_empty());
    assert!(!has_effects(&mut w, c));
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, true)], "listed until the holder's update");
    assert!(update(&mut w, None, c).is_empty(), "dropped with no second event");
    assert!(w.get(c).unwrap().effects.is_empty());
}

/// Property 5, the simulated death: ending a simulated death (1045) revives the holder only when no death effect is on
/// top and no other simulated death is listed (`RemoveEffect` 0x007A08E0, the tests at 0x007A0992 and 0x007A099F). The
/// revival is the creature's `OnRevive` (0x006B3690), which turns its look-at on: the host's switch.
#[test]
fn p5_ending_a_simulated_death_revives_only_with_no_death_on_top_and_no_other_listed() {
    let (mut w, c) = holder("");
    apply_kind(&mut w, None, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, None, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0);
    w.look_at_switches.clear();
    let handles = get_effects(&mut w, c);
    assert_eq!(handles.len(), 2);
    remove_handle(&mut w, c, handles[0].clone());
    assert!(w.look_at_switches.is_empty(), "another simulated death is listed");
    remove_handle(&mut w, c, handles[1].clone());
    assert_eq!(w.look_at_switches, [(c, true)], "the last one's end revives");

    let (mut w, c) = holder("");
    apply_kind(&mut w, None, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
    w.look_at_switches.clear();
    remove_kind(&mut w, c, TYPE_SIMULATE_DEATH);
    assert_eq!(listed(&w, c)[0], (TYPE_SIMULATE_DEATH, true), "ended");
    assert!(w.look_at_switches.is_empty(), "a death effect is on top: no revival");
}

/// Property 6, its first clause: on a holder with a valid death-duration effect another is listed invalid without apply
/// or event (`EffectsManager::AddEffect` 0x007A1920: `CollectMatchingEffects` for duration type 6 found one, so
/// `ApplyEffect` is not called).
#[test]
fn p6_a_second_death_duration_effect_is_listed_invalid_without_apply_or_event() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"]);
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
    assert!(log.is_empty(), "no event: {log:?}");
    assert_eq!(listed(&w, c), [(TYPE_DEATH, false), (TYPE_DEATH, true)]);
}

/// Property 6, the visuals: while the death stands the innate visual effects show nothing and a new innate one makes no
/// visual (`ApplyDeathEffectHandler` 0x007A12E0, `ApplyVisualEffect` 0x007A00A0); its removal shows them again
/// (`RemoveDeathEffectHandler` 0x007A1410).
#[test]
fn p6_innate_visuals_show_nothing_under_a_death_and_again_after_it() {
    const SECOND_VISUAL: i32 = 78;
    let innate = |w: &mut World, c: u32, row: i32| apply_visual(w, c, row, DURATION_INNATE);
    let rows = |w: &World| w.applied_visuals.iter().map(|v| v.2).collect::<Vec<_>>();
    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    innate(&mut w, c, VISUAL);
    assert_eq!(rows(&w), [VISUAL]);
    assert_eq!(held_pictures(&w, c).len(), 1);
    w.applied_visuals.clear();
    write_health(&mut w, c, 0.0);
    assert_eq!(deaths(&w, c), 1);
    assert!(held_pictures(&w, c).is_empty(), "the death stops the innate visual");
    innate(&mut w, c, SECOND_VISUAL);
    assert!(
        rows(&w).is_empty(),
        "an innate visual applied under the death makes none"
    );
    write_health(&mut w, c, 20.0);
    assert_eq!(
        rows(&w),
        [VISUAL, SECOND_VISUAL],
        "the death's removal shows them again"
    );
}

/// Property 6, the visuals, what a placement of the holder's graphics would draw: an innate visual effect applied while
/// the death stands has no visual (`ApplyVisualEffect` 0x007A00A0 answers before it makes one), so the holder has no
/// picture to make for it until the death's removal applies it again (`RemoveDeathEffectHandler` 0x007A1410).
#[test]
#[ignore = "an innate visual effect applied under a death is listed with a picture to make (held_pictures names it): it must be held as stopped, as the ones the death stopped are, until the death's removal"]
fn p6_an_innate_visual_applied_under_a_death_has_no_picture_until_the_deaths_removal() {
    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    write_health(&mut w, c, 0.0);
    assert_eq!(deaths(&w, c), 1);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    assert!(held_pictures(&w, c).is_empty());
    write_health(&mut w, c, 20.0);
    assert_eq!(held_pictures(&w, c).len(), 1);
}

/// Property 7, the products: several effects of type 9 or 11 (movement rate), or 10 (alpha), give the holder the product
/// of their engine float 1, recomputed without an effect when it is removed (`GetEffectFloatProduct` 0x0079F910,
/// `ApplyMovementRate` 0x007A0610, `RemoveMovementRate` 0x007A0690, `ApplyAlpha` 0x007A06F0, `RemoveAlpha` 0x0079FA30).
#[test]
fn p7_movement_rate_and_alpha_effects_give_the_product_of_their_engine_float_1() {
    let factor = |w: &mut World, c: u32, kind: i32, by: f32| {
        let e = made(w, None, c, kind);
        let e = set(w, c, SET_EFFECT_ENGINE_FLOAT, e, 1, Value::Float(by));
        apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
    };
    let (mut w, c) = holder("");
    let speed = |w: &World| w.get(c).unwrap().creature.speed_multiplier;
    factor(&mut w, c, TYPE_MOVEMENT_RATE, 1.5);
    assert_eq!(speed(&w), Some(1.5));
    factor(&mut w, c, TYPE_MOVEMENT_RATE_DEBUFF, 0.5);
    assert_eq!(speed(&w), Some(0.75), "both types in one product");
    remove_kind(&mut w, c, TYPE_MOVEMENT_RATE);
    assert_eq!(speed(&w), Some(0.5), "without the removed one");
    remove_kind(&mut w, c, TYPE_MOVEMENT_RATE_DEBUFF);
    assert_eq!(speed(&w), Some(1.0));

    factor(&mut w, c, TYPE_ALPHA, 0.5);
    factor(&mut w, c, TYPE_ALPHA, 0.5);
    assert_eq!(w.get(c).unwrap().fade_scale, 0.25);
    let first = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, first);
    assert_eq!(w.get(c).unwrap().fade_scale, 0.5, "without the removed one");
    remove_kind(&mut w, c, TYPE_ALPHA);
    assert_eq!(w.get(c).unwrap().fade_scale, 1.0);
}

/// Property 7, the sum: for type 1016 the creature gets the sum of the effects' script float 0 (the apply's sum at
/// 0x007A1124, the removal's in `RemoveEffect` 0x007A08E0).
#[test]
fn p7_upkeep_effects_give_the_creature_the_sum_of_their_script_float_0() {
    let upkeep = |w: &mut World, c: u32, cost: f32| {
        let e = made(w, None, c, TYPE_UPKEEP);
        let e = set(w, c, SET_EFFECT_FLOAT, e, 0, Value::Float(cost));
        apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
    };
    let (mut w, c) = holder("");
    let cost = |w: &World| w.get(c).unwrap().creature.ability_upkeep_cost;
    upkeep(&mut w, c, -20.0);
    assert_eq!(cost(&w), -20.0);
    upkeep(&mut w, c, -30.0);
    assert_eq!(cost(&w), -50.0);
    let first = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, first);
    assert_eq!(cost(&w), -30.0, "without the removed one");
}

/// Property 8, the flags: an object's effect flags are its class's default flags ORed with the flags of every valid
/// effect (`GetEffectsFlags` 0x00A64740 over `GetEffectFlags` 0x00A646E0; a creature's default is its appearance's
/// DefaultEffectFlags).
#[test]
fn p8_the_effect_flags_are_the_class_default_ored_with_every_valid_effects() {
    const APPEARANCE: i32 = 10;
    const DEFAULT_FLAGS: i32 = 3;
    const OTHER: i32 = 1501;
    const OTHER_FLAGS: i32 = 0x40;
    const REFUSED_FLAGS: i32 = 0x100;
    const ROWS: Tables = Tables {
        ints: &[
            (2, "DefaultEffectFlags", APPEARANCE, DEFAULT_FLAGS),
            (136, "Flags", SCRIPTED, SHOWN_FLAGS),
            (136, "Flags", OTHER, OTHER_FLAGS),
        ],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    w.get_mut(c).unwrap().appearance = APPEARANCE;
    assert_eq!(
        flags(&mut w, Some(&ROWS), c),
        DEFAULT_FLAGS,
        "no effect: the class's default"
    );
    apply_kind(&mut w, Some(&ROWS), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, Some(&ROWS), c, OTHER, DURATION_PERMANENT, 0.0);
    assert_eq!(flags(&mut w, Some(&ROWS), c), DEFAULT_FLAGS | SHOWN_FLAGS | OTHER_FLAGS);
    // An invalid effect's flags are not in it: a camera shake the apply refuses.
    let e = made(&mut w, Some(&ROWS), c, TYPE_CAMERA_SHAKE);
    let e = cmd(&mut w, None, c, SET_EFFECT_FLAGS, &[e, Value::Int(REFUSED_FLAGS)])
        .0
        .remove(0);
    apply(&mut w, Some(&ROWS), c, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(listed(&w, c)[2], (TYPE_CAMERA_SHAKE, true));
    assert_eq!(flags(&mut w, Some(&ROWS), c), DEFAULT_FLAGS | SHOWN_FLAGS | OTHER_FLAGS);
}

/// Property 8, the top: the effect owning the object's animation is the one of highest animation priority above 0, the
/// later of equals, a death-duration effect ranking 999 (`EffectList::SelectTop` 0x00A64900 and 0x00A64640,
/// `CGameEffect::GetAnimationPriority` 0x00A65380).
#[test]
fn p8_the_animation_is_owned_by_the_highest_priority_the_later_of_equals_a_death_ranking_999() {
    const LOW: i32 = 1502;
    const EQUAL: i32 = 1501;
    const UNRANKED: i32 = 1503;
    const ROWS: Tables = Tables {
        ints: &[
            (136, "Priority", SCRIPTED, 5),
            (136, "Animation", SCRIPTED, 300),
            (136, "Priority", EQUAL, 5),
            (136, "Animation", EQUAL, 301),
            (136, "Priority", LOW, 3),
            (136, "Animation", LOW, 302),
            (136, "Priority", UNRANKED, 0),
            (136, "Animation", UNRANKED, 303),
        ],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    let top = |w: &World| top(w, c);
    apply_kind(&mut w, Some(&ROWS), c, UNRANKED, DURATION_PERMANENT, 0.0);
    assert_eq!(top(&w), None, "priority 0 owns nothing");
    apply_kind(&mut w, Some(&ROWS), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    assert_eq!(top(&w), Some(SCRIPTED));
    apply_kind(&mut w, Some(&ROWS), c, LOW, DURATION_PERMANENT, 0.0);
    assert_eq!(top(&w), Some(SCRIPTED), "a lower priority does not take it");
    apply_kind(&mut w, Some(&ROWS), c, EQUAL, DURATION_PERMANENT, 0.0);
    assert_eq!(top(&w), Some(EQUAL), "the later of equals");
    apply_kind(&mut w, Some(&ROWS), c, TYPE_DEATH, DURATION_DEATH, 0.0);
    assert_eq!(top(&w), Some(TYPE_DEATH), "a death-duration effect ranks 999");
}

/// Property 9, the list a save writes: each object's list without its invalid effects (`EffectList::Save` 0x00A64E20).
/// The fields written for each effect are the save writer's, outside this crate.
#[test]
fn p9_a_save_is_given_the_list_without_its_invalid_effects() {
    let (mut w, c) = holder("");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, None, c, TYPE_CAMERA_SHAKE, DURATION_PERMANENT, 0.0);
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false), (TYPE_CAMERA_SHAKE, true)]);
    let saved: Vec<i32> = super::holder::saved_effects(&w.get(c).unwrap().effects)
        .iter()
        .map(|e| e.kind)
        .collect();
    assert_eq!(saved, [TYPE_DAMAGE]);
}

/// Property 9, the load: a loaded effect raises no event when its object's placement applies it (a load only fills the
/// list, `EffectList::Load` 0x00A64B10; the placement's `ApplyAllEffects` 0x007A17D0 is called with 0). The apply does run:
/// the effect's visual is made.
#[test]
fn p9_a_loaded_effect_raises_no_event_when_its_holders_placement_applies_it() {
    let (mut w, c) = holder("keeper");
    let mut loaded = EffectData {
        id: 7,
        kind: SCRIPTED,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    loaded.engine.ints = vec![0, 0, VISUAL];
    w.get_mut(c).unwrap().effects.push(loaded);
    super::request_resume_effects(&mut w, c);
    assert!(requested(&mut w, None).is_empty(), "no APPLY_EFFECT");
    assert_eq!(w.applied_visuals, [(c, 7, VISUAL)], "applied all the same");
    assert_eq!(listed(&w, c), [(SCRIPTED, false)]);
}

/// Property 10, the inactive holder: an engine-type effect applied to an inactive holder is listed and does nothing
/// until the holder's effects are applied again (`ApplyEffect` 0x007A0E30 runs a type's handler only if the holder's slot
/// 27 answers active).
#[test]
fn p10_an_engine_effect_on_an_inactive_holder_does_nothing_until_its_effects_are_applied_again() {
    let (mut w, c) = holder("");
    w.set_active(c, false);
    requested(&mut w, None);
    let e = made(&mut w, None, c, TYPE_MOVEMENT_RATE);
    let e = set(&mut w, c, SET_EFFECT_ENGINE_FLOAT, e, 1, Value::Float(1.5));
    apply(&mut w, None, c, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(listed(&w, c), [(TYPE_MOVEMENT_RATE, false)], "listed, valid");
    let speed = w.get(c).unwrap().creature.speed_multiplier;
    assert!(speed.is_none_or(|by| by == 1.0), "its handler has not run: {speed:?}");
    w.set_active(c, true);
    requested(&mut w, None);
    assert_eq!(w.get(c).unwrap().creature.speed_multiplier, Some(1.5));
}

/// Property 10, the suspension: a holder suspended and resumed has no script hear of it (`RemoveAllEffects` 0x007A1710
/// and `ApplyAllEffects` 0x007A17D0 run every remove and apply with the events off), and its effects stay listed and valid.
#[test]
fn p10_a_holder_suspended_and_resumed_runs_no_script() {
    let (mut w, c) = holder("keeper");
    let e = made(&mut w, Some(&SHOWN), c, SCRIPTED);
    let e = set(&mut w, c, SET_EFFECT_ENGINE_INTEGER, e, 2, Value::Int(VISUAL));
    let log = apply(&mut w, Some(&SHOWN), c, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(log[0], APPLY_EFFECT);
    w.applied_visuals.clear();
    w.set_active(c, false);
    assert!(requested(&mut w, Some(&SHOWN)).is_empty(), "no REMOVE_EFFECT");
    assert!(held_pictures(&w, c).is_empty(), "suspended: its visual is stopped");
    w.set_active(c, true);
    assert!(requested(&mut w, Some(&SHOWN)).is_empty(), "no APPLY_EFFECT");
    assert_eq!(w.applied_visuals.len(), 1, "resumed: its visual is made again");
    assert_eq!(listed(&w, c), [(SCRIPTED, false)]);
}

/// Property 1, whose script: the event runs on the script of the object the holder is (the holder's slot 10,
/// `CCObject::RunEventScript` adjustor 0x0069A130 into 0x00698960), not on the script of the effect's creator. The creator's
/// script here would mark the effect invalid; the holder's lets it stand and prints.
#[test]
fn p1_the_event_runs_on_the_holders_script_not_the_creators() {
    let (mut w, area) = world();
    let creator = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(creator).unwrap().script = "rejecter".into();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().script = "keeper".into();
    let e = made(&mut w, None, creator, TYPE_DAMAGE);
    let e = set(&mut w, creator, SET_EFFECT_INTEGER, e, 0, Value::Int(42));
    let log = apply(&mut w, None, creator, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(TYPE_DAMAGE, false)],
        "the creator's script did not run"
    );
    let id = w.get(c).unwrap().effects[0].id.to_string();
    assert_eq!(log, [APPLY_EFFECT, "1013", "42", id.as_str(), "0"]);
    assert_eq!(remove_kind(&mut w, c, TYPE_DAMAGE)[0], REMOVE_EFFECT_EVENT);
}

/// Every script name answers one script: the holder's event script of a test that asks what its event carries.
struct Always(Arc<Script>);

impl Scripts for Always {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        Some(self.0.clone())
    }
}

/// Property 1, the event's creator: APPLY_EFFECT and REMOVE_EFFECT are made by the plain `CScriptEvent` constructor
/// (0x0069BAC0 from `RaiseApplyEffect` 0x0079FE90 and `RaiseRemoveEffect` 0x007A0840), so GetEventCreator answers
/// OBJECT_INVALID in both, whoever made the effect.
#[test]
fn p1_the_apply_and_remove_events_carry_no_creator() {
    // PrintObject(GetEventCreator(GetCurrentEvent()), 0)
    let prints_creator = Script::assemble(
        "holder",
        vec![
            Op::Const(Value::Int(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
            Op::Action {
                command: PRINT_OBJECT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    let mut scripts = Always(Arc::new(prints_creator));
    let (mut w, area) = world();
    let creator = creature(&mut w, area, 0, Vec3::ZERO);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().script = "holder".into();
    let e = made(&mut w, None, creator, TYPE_DAMAGE);
    let args = [
        Value::Int(DURATION_PERMANENT),
        e,
        Value::Object(c),
        Value::Float(0.0),
        Value::Object(creator),
        Value::Int(0),
    ];
    let (_, applied) = cmd_with(
        &mut w,
        None,
        creator,
        ENGINE_APPLY_EFFECT_ON_OBJECT,
        &args,
        &mut scripts,
    );
    assert_eq!(applied, [format!("{OBJECT_INVALID:x}")], "APPLY_EFFECT");
    let args = [
        Value::Object(c),
        Value::Int(TYPE_DAMAGE),
        Value::Int(0),
        Value::Object(OBJECT_INVALID),
    ];
    let (_, removed) = cmd_with(&mut w, None, creator, REMOVE_EFFECTS_BY_PARAMETERS, &args, &mut scripts);
    assert_eq!(removed, [format!("{OBJECT_INVALID:x}")], "REMOVE_EFFECT");
}

/// Property 2, the death: a death effect whose APPLY_EFFECT script marks it invalid is refused as any other
/// (`ApplyDeathEffectHandler` 0x007A12E0 answers 1 at the test at 0x007A137B, before its walk and before slot 7): the innate
/// visuals stay shown, no death animation is queued, and the holder has no valid death effect.
#[test]
fn p2_a_death_its_script_marks_invalid_stops_no_innate_visual_and_queues_no_animation() {
    let (mut w, c) = holder("rejecter");
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    assert_eq!(held_pictures(&w, c).len(), 1);
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"]);
    assert_eq!(listed(&w, c)[1], (TYPE_DEATH, true));
    assert_eq!(deaths(&w, c), 0);
    assert_eq!(held_pictures(&w, c).len(), 1, "the innate visual is not stopped");
    assert!(!animation_queued(&w, c));
}

/// Property 4, the temporary effect with an animation: a temporary effect whose animation has a priority above 0 and a
/// clip that plays once lasts the script's duration and the clip's length (`ApplyEffect` 0x007A0E30 adds
/// `GetNodeLengthById` to the duration at 0x007A1244 when `IsAnimationLooping` answers no).
#[test]
fn p4_a_temporary_effect_with_an_animation_lasts_its_duration_and_the_clip() {
    const KNOCKDOWN: i32 = 1014;
    let data = Fixture::default()
        .tables(
            TableRows::default()
                .int(136, "Priority", KNOCKDOWN, 981)
                .int(136, "Animation", KNOCKDOWN, 148),
        )
        .clips(Clips::default().length(ANY, 148, 1.5));
    let (mut w, c) = holder("keeper");
    w.now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_TEMPORARY, 0.5);
    // 0.5 s of the script and 1.5 s of the clip.
    w.now = 11.9;
    assert!(update(&mut w, Some(&data), c).is_empty());
    assert_eq!(listed(&w, c), [(KNOCKDOWN, false)]);
    w.now = 12.0;
    assert_eq!(update(&mut w, Some(&data), c)[0], REMOVE_EFFECT_EVENT);
}

/// Property 5, RemoveEffect by the effect's handle (`ScriptCommand::REMOVEEFFECT` 0x00674590): it runs REMOVE_EFFECT as
/// the removal by filter does, and once: an effect ended already, still listed, is no valid match of a second removal
/// (`EndEffect` 0x007A0A90 acts on a valid effect alone), so no second event runs.
#[test]
fn p5_remove_effect_by_handle_runs_remove_effect_and_an_ended_effect_is_not_ended_again() {
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    let id = w.get(c).unwrap().effects[0].id.to_string();
    let handle = get_effects(&mut w, c).remove(0);
    assert_eq!(
        remove_handle(&mut w, c, handle.clone()),
        [REMOVE_EFFECT_EVENT, "1013", "42", id.as_str(), "0"]
    );
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, true)]);
    assert!(remove_handle(&mut w, c, handle).is_empty(), "by handle again: no event");
    assert!(remove_kind(&mut w, c, TYPE_DAMAGE).is_empty(), "by filter: no event");
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, true)]);
}

/// Property 5, the visual: an effect ended by a removal has the visual it made stopped at that removal, not at the
/// holder's update (`RemoveEffect` 0x007A08E0: for a scripted type `RaiseRemoveEffect` 0x007A0840 calls `RemoveVisualEffect`
/// 0x007A0150 at 0x007A08C0; for type 4 that function is the remove handler).
#[test]
fn p5_an_ended_effects_visual_is_stopped_at_the_removal() {
    let (mut w, c) = holder("keeper");
    let e = made(&mut w, Some(&SHOWN), c, SCRIPTED);
    let e = set(&mut w, c, SET_EFFECT_ENGINE_INTEGER, e, 2, Value::Int(VISUAL));
    apply(&mut w, Some(&SHOWN), c, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(held_pictures(&w, c).len(), 1);
    remove_kind(&mut w, c, SCRIPTED);
    assert!(held_pictures(&w, c).is_empty(), "a scripted type's visual");

    let (mut w, c) = holder("");
    apply_visual(&mut w, c, VISUAL, DURATION_PERMANENT);
    assert_eq!(held_pictures(&w, c).len(), 1);
    remove_kind(&mut w, c, 0);
    assert!(held_pictures(&w, c).is_empty(), "a visual effect's");
}

/// Property 6, the death's events and creator: the death effect the creature's health reaching 0 adds has the creature
/// as its creator (`SEffectsHolder::ApplyDeathEffect` 0x007A1A40) and raises APPLY_EFFECT; the health rising ends it with
/// REMOVE_EFFECT on the holder's script, the effect invalid in it (`RemoveDeathEffectHandler` 0x007A1410 calls
/// `RaiseRemoveEffect` at 0x007A1442; `EndEffect` 0x007A0A90 set the invalid word first).
#[test]
fn p6_the_creatures_death_effect_is_its_own_and_its_removal_runs_remove_effect() {
    let (mut w, c) = holder("keeper");
    write_health(&mut w, c, 20.0);
    let log = write_health(&mut w, c, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"]);
    let death = w.get(c).unwrap().effects.iter().find(|e| e.kind == TYPE_DEATH).unwrap();
    assert_eq!(death.creator, c);
    let id = death.id.to_string();
    let log = write_health(&mut w, c, 20.0);
    // The event's type, the effect's type, its integer 0, its id; GetHasEffects passes over it, the holder's only effect.
    assert_eq!(log.len(), 5, "{log:?}");
    assert_eq!(log[..2], [REMOVE_EFFECT_EVENT, "7"]);
    assert_eq!(log[3..], [id.as_str(), "0"]);
}

/// Property 8, the top after an end: an effect a removal ends outside its holder's update still owns the holder's
/// animation while it is listed (the list's top is found again only when the list drops an effect, `EffectList::RemoveEffect`
/// 0x00A64840), though its flags are passed over at once (0x00A646E0); the update that drops it gives the animation to the next.
#[test]
fn p8_an_ended_effect_owns_the_animation_until_the_holders_update_drops_it() {
    const LOW: i32 = 1502;
    const LOW_FLAGS: i32 = 0x40;
    const ROWS: Tables = Tables {
        ints: &[
            (136, "Priority", SCRIPTED, 5),
            (136, "Animation", SCRIPTED, 300),
            (136, "Flags", SCRIPTED, SHOWN_FLAGS),
            (136, "Priority", LOW, 3),
            (136, "Animation", LOW, 302),
            (136, "Flags", LOW, LOW_FLAGS),
        ],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&ROWS), c, LOW, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, Some(&ROWS), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    assert_eq!(top(&w, c), Some(SCRIPTED));
    remove_kind(&mut w, c, SCRIPTED);
    assert_eq!(flags(&mut w, Some(&ROWS), c), LOW_FLAGS, "its flags are gone at once");
    assert_eq!(top(&w, c), Some(SCRIPTED), "still the top while it is listed");
    update(&mut w, Some(&ROWS), c);
    assert_eq!(top(&w, c), Some(LOW));
}

/// Property 9, the id counter: a save keeps the id the next effect takes and a load puts it back, so effects made after a
/// load number on from the saved ones (the counter 0x00C1CF10, the save's SavegameEffectStartingID 16626); a save with
/// none numbers from 1. Core's seam is [`super::effect_counter`] and [`super::restore_effect_counter`].
#[test]
fn p9_the_effect_id_counter_goes_on_from_the_saved_one() {
    const SAVED: i32 = 40;
    let id_of = |w: &mut World, e: Value| match cmd(w, None, OBJECT_INVALID, GET_EFFECT_ID, &[e]).0[..] {
        [Value::Int(id)] => id,
        ref other => panic!("{other:?}"),
    };
    let (mut w, c) = holder("");
    let next = super::effect_counter(&w);
    let e = made(&mut w, None, c, TYPE_DAMAGE);
    assert_eq!(id_of(&mut w, e), next);
    assert_eq!(super::effect_counter(&w), next + 1);
    let (mut loaded, c) = holder("");
    super::restore_effect_counter(&mut loaded, SAVED);
    let e = made(&mut loaded, None, c, TYPE_DAMAGE);
    assert_eq!(id_of(&mut loaded, e), SAVED);
    super::restore_effect_counter(&mut loaded, 0);
    let e = made(&mut loaded, None, c, TYPE_DAMAGE);
    assert_eq!(id_of(&mut loaded, e), 1);
}

/// Property 10, what a resume leaves alone: applying a holder's effects again (`ApplyAllEffects` 0x007A17D0) is not their
/// add: a temporary effect's time is not started again, and under a standing death the innate visuals stay stopped
/// (`ApplyVisualEffect` 0x007A00A0 answers 0 for an innate one under a death).
#[test]
fn p10_a_resume_starts_no_effects_time_again_and_shows_no_innate_visual_under_a_death() {
    let (mut w, c) = holder("keeper");
    w.now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    w.now = 12.0;
    super::request_resume_effects(&mut w, c);
    assert!(requested(&mut w, None).is_empty());
    w.now = 14.9;
    assert!(update(&mut w, None, c).is_empty());
    w.now = 15.0;
    assert_eq!(
        update(&mut w, None, c)[0],
        REMOVE_EFFECT_EVENT,
        "five seconds from its add"
    );

    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    write_health(&mut w, c, 0.0);
    w.applied_visuals.clear();
    super::request_resume_effects(&mut w, c);
    requested(&mut w, None);
    assert!(
        w.applied_visuals.iter().all(|v| v.2 != VISUAL),
        "{:?}",
        w.applied_visuals
    );
    assert!(held_pictures(&w, c).is_empty());
}

/// Property 11: a type whose effects.gda row sets CameraFollow puts its holder on the explore camera's follow list at
/// the apply (`ApplyEffect` 0x007A0E30: `SetObjectFollowed(id, true)` at 0x007A0ED7), and the effect's removal takes the
/// holder off at once (`RemoveEffect` 0x007A08E0 at 0x007A0928); a type without the column leaves the list alone. The follow
/// comes before the handler dispatch, so a type with an engine handler (the alpha, 10) is followed too.
#[test]
fn p11_a_camera_follow_types_holder_is_followed_from_the_apply_to_the_removal() {
    const FOLLOWED: Tables = Tables {
        ints: &[(136, "CameraFollow", SCRIPTED, 1), (136, "CameraFollow", TYPE_ALPHA, 1)],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&FOLLOWED), c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert!(w.interface.camera_followed.is_empty(), "a type without the column");
    apply_kind(&mut w, Some(&FOLLOWED), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    assert_eq!(w.interface.camera_followed, [c]);
    remove_kind(&mut w, c, SCRIPTED);
    assert!(w.interface.camera_followed.is_empty(), "off at the removal");
    apply_kind(&mut w, Some(&FOLLOWED), c, TYPE_ALPHA, DURATION_PERMANENT, 0.0);
    assert_eq!(w.interface.camera_followed, [c], "a type with an engine handler");
}

/// The clips of a holder with a model, whose tree says of the effect's clip whether it loops (`AnimBase::IsAnimationLooping`
/// 0x00A5E940 asks the tree for a row with a name, 0x00A5E966): the rest is the fixture's.
struct Tree {
    rows: Fixture,
    loops: bool,
}

impl Data for Tree {
    fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
        self.rows.m2da_int(table, column, row, file)
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
        self.rows.m2da_float(table, column, row, file)
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<String> {
        (table == 0 && column == "AnimName").then(|| format!("anim{row}"))
    }
    fn animation_length(&self, appearance: i32, gender: i32, row: i32) -> Option<f32> {
        self.rows.animation_length(appearance, gender, row)
    }
    fn clip_loops(&self, _appearance: i32, _gender: i32, _row: i32) -> crate::animation::ClipNodeLoops {
        Some(Some(self.loops))
    }
}

/// Property 4, the looping clip: the clip's length is added to a temporary effect's duration only when the clip plays
/// once; a looping clip adds nothing (`ApplyEffect` 0x007A0E30, the test of `IsAnimationLooping` before the add at
/// 0x007A1244).
#[test]
fn p4_a_looping_clip_adds_nothing_to_a_temporary_effects_duration() {
    const KNOCKDOWN: i32 = 1014;
    let ends_at = |loops: bool| {
        let data = Tree {
            rows: Fixture::default()
                .tables(
                    TableRows::default()
                        .int(136, "Priority", KNOCKDOWN, 981)
                        .int(136, "Animation", KNOCKDOWN, 148),
                )
                .clips(Clips::default().length(ANY, 148, 1.5)),
            loops,
        };
        let (mut w, c) = holder("keeper");
        w.now = 10.0;
        update(&mut w, None, c);
        apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_TEMPORARY, 0.5);
        // The updates at which the two lengths are reached: the duration alone, then the duration and the clip.
        [10.5, 12.0].into_iter().find(|&at| {
            w.now = at;
            !update(&mut w, Some(&data), c).is_empty()
        })
    };
    assert_eq!(ends_at(true), Some(10.5), "a looping clip: the script's duration alone");
    assert_eq!(
        ends_at(false),
        Some(12.0),
        "a clip that plays once: the duration and the clip"
    );
}

/// Property 8, the sync refusal's other half: a sync effect refused for its partner's distance ends the partner's effects
/// of its ability and creator (`ApplyEffect` 0x007A0E30 at 0x007A1096, the object of the effect's sync partner): the
/// spider's OVERWHELMING, applied too far from its prey, takes the prey's OVERWHELMED off and is itself listed invalid.
#[test]
fn p8_a_sync_effect_refused_for_distance_ends_its_partners_effects_of_the_ability() {
    const OVERWHELMED: i32 = 1042;
    const OVERWHELMING: i32 = 1043;
    const ABILITY: i32 = 90133;
    let data = Fixture::default().tables(
        TableRows::default()
            .int(136, "Priority", OVERWHELMED, 10)
            .int(136, "Priority", OVERWHELMING, 10)
            .int(136, "Animation", OVERWHELMED, 2055)
            .int(136, "Animation", OVERWHELMING, 2019)
            .float(101, "Percentage", ABILITY, 0.1)
            .float(101, "Distance", ABILITY, 2.1),
    );
    // ApplyEffectOnObject(duration type, SetEffectObject(Effect(kind), 1, prey), target, 10.0, the spider, the ability).
    let sync = |w: &mut World, spider: u32, target: u32, kind: i32, prey: u32, duration_type: i32| {
        let e = made(w, Some(&data), spider, kind);
        let e = set(
            w,
            spider,
            crate::scripting::commands::names::SET_EFFECT_OBJECT,
            e,
            1,
            Value::Object(prey),
        );
        let args = [
            Value::Int(duration_type),
            e,
            Value::Object(target),
            Value::Float(10.0),
            Value::Object(spider),
            Value::Int(ABILITY),
        ];
        cmd(w, Some(&data), spider, ENGINE_APPLY_EFFECT_ON_OBJECT, &args);
    };
    let (mut w, area) = world();
    let spider = creature(&mut w, area, 0, Vec3::ZERO);
    let prey = creature(&mut w, area, 0, Vec3::new(0.0, 2.0, 0.0));
    sync(&mut w, spider, prey, OVERWHELMED, prey, DURATION_PERMANENT);
    assert_eq!(listed(&w, prey), [(OVERWHELMED, false)], "within Distance and a metre");
    // 3.2 m against 2.1 + 1.0.
    w.get_mut(prey).unwrap().position = Vec3::new(0.0, 3.2, 0.0);
    sync(&mut w, spider, spider, OVERWHELMING, prey, DURATION_TEMPORARY);
    assert_eq!(listed(&w, spider), [(OVERWHELMING, true)], "refused");
    assert_eq!(
        listed(&w, prey),
        [(OVERWHELMED, true)],
        "the partner's effect of the ability is ended"
    );
}

/// Property 12: an effect of type 2 (the interactive marker) has its visual hidden at each of its holder's updates while
/// the LootShimmer option is off or the game is in a conversation, and made again at an update with the option on and the
/// game in neither a conversation nor a cutscene; the effect stays listed and valid throughout (`AgeEffect` 0x007A0B10:
/// the tests at 0x007A0BD4 to 0x007A0BDD, `RemoveVisualEffect` at 0x007A0BF1, `ApplyVisualEffect` at 0x007A0BE6). The step
/// is type 2's alone: an innate visual a death stopped is not made again by it.
#[test]
fn p12_a_type_2_effects_visual_follows_the_loot_shimmer_option_and_the_game_mode_at_each_update() {
    use crate::gui::GameMode;
    const TYPE_MARKER: i32 = 2;
    let marker = |w: &World, c: u32| held_pictures(w, c).len();
    let (mut w, c) = holder("");
    w.interface.loot_shimmer = true;
    w.enter_mode(GameMode::Explore);
    apply_kind(&mut w, None, c, TYPE_MARKER, DURATION_PERMANENT, 0.0);
    assert_eq!(marker(&w, c), 1, "made at the apply with the option on");
    w.interface.loot_shimmer = false;
    update(&mut w, None, c);
    assert_eq!(marker(&w, c), 0, "the option off");
    assert_eq!(listed(&w, c), [(TYPE_MARKER, false)]);
    w.interface.loot_shimmer = true;
    update(&mut w, None, c);
    assert_eq!(marker(&w, c), 1, "the option on again");
    w.game_mode_controller.set_mode_for_test(GameMode::Dialog);
    update(&mut w, None, c);
    assert_eq!(marker(&w, c), 0, "a conversation");
    assert_eq!(listed(&w, c), [(TYPE_MARKER, false)]);

    // An innate visual a death stopped stays stopped through an update that would show a marker.
    let (mut w, c) = holder("");
    w.interface.loot_shimmer = true;
    w.enter_mode(GameMode::Explore);
    write_health(&mut w, c, 20.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    write_health(&mut w, c, 0.0);
    update(&mut w, None, c);
    assert!(held_pictures(&w, c).is_empty());
}

/// Property 4, what "meanwhile" is: the refusal of a second instant effect with an animation asks whether the holder's list
/// has an effect of the type, valid or not (`SEffectsHolder::HasEffectOfType` 0x0079F6C0 matches by type alone, called at
/// 0x007A120D). So after a script ends the first, a second is still refused until the holder's update has dropped the first
/// from the list.
#[test]
fn p4_a_second_instant_animated_effect_is_refused_while_an_ended_one_of_the_type_is_listed() {
    const KNOCKDOWN: i32 = 1014;
    let data = Fixture::default()
        .tables(
            TableRows::default()
                .int(136, "Priority", KNOCKDOWN, 981)
                .int(136, "Animation", KNOCKDOWN, 148),
        )
        .clips(Clips::default().length(ANY, 148, 1.5));
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    remove_kind(&mut w, c, KNOCKDOWN);
    assert_eq!(listed(&w, c), [(KNOCKDOWN, true)], "ended, listed until the update");
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(KNOCKDOWN, true), (KNOCKDOWN, true)],
        "refused: one of the type is listed"
    );
    update(&mut w, Some(&data), c);
    assert!(w.get(c).unwrap().effects.is_empty());
    apply_kind(&mut w, Some(&data), c, KNOCKDOWN, DURATION_INSTANT, 0.0);
    assert_eq!(listed(&w, c), [(KNOCKDOWN, false)], "the list is clear of the type");
}

/// Property 4, the instant effect's visual: an instant effect's visual is made once, at the apply, and is not among the
/// pictures its holder holds, which a placement of the holder's graphics makes again (`ApplyVisualEffect` 0x007A00A0 makes
/// none while the effect's handle is set, so applying the holder's effects again plays no second one).
#[test]
fn p4_an_instant_effects_visual_is_made_once_and_not_held() {
    let (mut w, c) = holder("");
    let e = made(&mut w, None, c, TYPE_DAMAGE);
    let e = set(&mut w, c, SET_EFFECT_ENGINE_INTEGER, e, 2, Value::Int(VISUAL));
    apply(&mut w, None, c, c, e, DURATION_INSTANT, 0.0);
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    assert!(held_pictures(&w, c).is_empty());
}
