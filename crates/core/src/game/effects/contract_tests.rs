//! The effects' requirements (the effects as the exe has them, GOG 1.05), each the description of the one test that
//! checks it, a file a mechanism under `contract_tests/`: an effect's life (apply, events, ageing, save), its removal
//! and the queries over a holder's list, the top animation and the sync pairs, the death, the visuals, the projectiles.
//! A test applies and removes effects as a script does (the script commands), runs the holder's update as its object's
//! update does (`SEffectsHolder::UpdateEffects` 0x007A1800, [`super::age::age_effects`]), writes a creature's health as
//! its stats do (`OnHealthChanged` 0x006BC4B0), runs the host's requests, saves and loads, and reads what a script, the
//! holder's own event script, the host or a save is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end: one trigger and one response; further conditions are the test's
//! named case rows. The timing is one of: `immediately` (inside the call, before it returns), `at the next update`,
//! `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in this order`; a continuous value
//! carries its tolerance. Timings over updates are asserted with [`crate::test_support::trace`] or the holder's update.
//!
//! The holders' event script is the one of [`super::tests_support::table`]: "keeper" prints its event's type, the
//! event's effect's type, integer 0 and id, and whether its object has any effect; "rejecter" then marks the effect
//! invalid.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled.
//!
//! 1. An instant effect of a type naming its visual row in its engine arguments (a scripted type, a paralysis, an area
//!    of effect, the death): the exe makes the visual at the apply (`StartEffectVisual` 0x0079FC10) and, unless its
//!    tree is an impact alone, takes it away at the effect's first update (`FitDurationToVisual` 0x0079FA70, from
//!    0x0079FBDC); Paragon tells the host of none (`visuals::make_named`).
//! 2. A visual whose handle the visual effects manager no longer finds is made again by `IsVisualUnstarted` 0x0079F330
//!    (0x0079F369); Paragon's host keeps every picture it is told to show, so the branch is not ported.
//! 3. `SEffectsHolder_CreateVisual` 0x00697830 refuses while the area's +0x234 is set (0x0069786E), only while a save
//!    is read (0x0068B36D); Paragon's host asks for no pictures then. Settled when the load's order is core's.
//! 4. The suspends and resumes a caller without `Functions` asks (activation, show, a cutscene actor's hide and show, a
//!    conversation's abort, a creature's equipped items) wait in `World::effects_requests` for the host's drain; the
//!    exe does them inside the call (`SetActive` 0x00698CD0 at 0x00698E22, `SetVisible` 0x0069A950 at 0x0069AA02,
//!    `SetEffectsActive` 0x006A0F10, `SetEquippedItemsEffectsActive` 0x006A00D0). The requirements state the drain.
//! 5. A stealthed creature outside the party: Paragon clears its dirty byte at once (`refresh_hand_item_stealth`); the
//!    exe keeps it set and shows the room flag again at each update until the model has a physics object (0x006BC46C
//!    to 0x006BC491).
//! 6. A death with no clip from the host: Paragon waits `DEATH_DELAY` (2 s); the exe ends the step at the end of
//!    sub-action 51's clip (`ExecuteEffect` 0x007AAC10, 0x007AB417, `AnimationStepLength` 0x006957A0). The
//!    requirements state the case where the host plays the clip, in which both agree.
//! 7. The frame of the death's first tick: Paragon takes each `expire_effects` as sub-action 51's tick (0x007AB313);
//!    when command 32 first ticks in the frame it is queued (`StepCommands` 0x0073D320) is to be read or measured.
//! 8. The saved sub-action 51 writes its object 2 (a sync partner) as none; the handler writes it at 0x007AAF55. No
//!    requirement states the partner until that write is read.
//! 9. The pose's Dead row in place of the effect's for a creature whose effects disable movement or combat and whose
//!    next animation is of state 1 (0x007AB07A, 0x007AB09F): the next animation's state is the host's.
//! 10. A pose clip counts as looping only when longer than 0.05 s (`PoseClip::passed`), a bound with no exe address;
//!     the requirements' clips do not reach it.
//! 11. A projectile whose model fails: `CProjectile::Start` writes +0x444 = 1 (0x007E8747) over `MarkForRemoval`'s 2
//!     (0x007E6850) unless the manager's update saw the 2 first; on the threaded load the two race the frame in the
//!     exe. The requirements take the order Paragon's load gives (the mark kept); the exe's is settled only by a broken
//!     row measured in the running game.
//! 12. A negative individual-impact delay at the day's start is carried into the next day (0x00A35B90); the
//!     requirement states only that it is not due within 1000 s.
//! 13. A ballistic row too slow for its point is removed at its launch; the code cites no address inside the launch
//!     (0x007E80E0), so the requirement cites the launch alone.
//! 14. The summon redirect (`holder::summon_redirect`, `SelectDefaultCharacter` 0x0060C890; `summon_effect_object`,
//!     `GetSummonEffectObject` 0x006BCE50) has no caller in core or the app; its requirements ask the rule at its
//!     boundary until the interface's screens call it.
//! 15. Whether `ApplyEffect` 0x007A0E30 tells the holder its effects changed when an apply-again walk reaches a listed
//!     effect (`ForEachMatchingEffect` 0x0079F5D0 calls slot 0x34 for neither answer 0 nor 3): no row asserts it.
//! 16. The revive's other steps (the hard command clear, the dead time, CREATURE_SPAWN_DEAD) and the stealth mark's
//!     reach into an item's property visual are the creature's and the items' areas, not requirements here.

use std::sync::Arc;

use super::animation::top_animation_effect;
use super::death::TYPE_SIMULATE_DEATH;
use super::tests_support::table;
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
    crate::game::effects::suspend::apply_requested_effects(&mut f);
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
        .map(|o| o.properties.value(HEALTH, CURRENT))
        .as_ref()
        .copied()
        .unwrap_or(0.0);
    w.get_mut(c).unwrap().properties.store(HEALTH, CURRENT, value);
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

/// Every script name answers one script: the holder's event script of a test that asks what its event carries.
struct Always(Arc<Script>);

impl Scripts for Always {
    fn load(&mut self, _name: &str) -> Option<Arc<Script>> {
        Some(self.0.clone())
    }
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

mod animation;
mod death;
mod hand_items;
mod life;
mod models;
mod paperdoll;
mod projectiles;
mod queries;
mod removal;
mod suspension;
mod visuals;

/// A world whose hero wears an item in its main hand: the world, the hero and the item.
fn armed() -> (World, u32, u32) {
    let mut w = World::default();
    let creature = w.hero();
    let area = w.get(creature).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.get_mut(creature).unwrap().equipped.insert(0, item);
    (w, creature, item)
}

/// The abilities of an item's valid effects.
fn marks(w: &World, item: u32) -> Vec<i32> {
    effect_on(w, item).iter().map(|e| e.ability).collect()
}
