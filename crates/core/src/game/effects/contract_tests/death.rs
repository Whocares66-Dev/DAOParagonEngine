//! The effects' requirements: a creature's death. The death effect (type 7) as the effects manager applies and removes
//! it (`ApplyDeathEffectHandler` 0x007A12E0, `RemoveDeathEffectHandler` 0x007A1410), the death sub-action that plays it
//! out (`CSSubActionHandler::ExecuteEffect` 0x007AAC10, its death branch), the creature's two hooks
//! (`SEffectsHolder_OnDeath` 0x006B3620, `SEffectsHolder_OnRevive` 0x006B3690), a spawn placed dead
//! (`CCCreature::ApplySpawnDead` 0x006BF710), the scripts' `HasDeathEffect` and the blood of the death animations'
//! events.

use super::*;
use crate::ai::ai_level::{ai_level, update_ai_level};
use crate::game::combat::aoe::{ENTER, EXIT, refresh_trigger_membership};
use crate::game::commands::{CommandData, WAIT};
use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::animation::{DEATH_PRIORITY, TYPE_PARALYZE, executing_effect, update_execute_effect};
use crate::game::effects::death::{
    DEAD, DIE_ANIMATION, DeathPlay, SPAWN_DEAD, SPAWNED_DEAD_MARK, death_placement, death_shown, death_step,
    execute_effect_holds_dead, get_death_animation, play_death,
};
use crate::game::effects::engine_adds::{DEATHBLOW_BLOOD_EFFECT, DECAPITATE_BLOOD_VFX, VfxPlace, WEAPON_BLOCKED_VFX};
use crate::game::effects::{DURATION_EQUIPPED, DURATION_INSTANT, TYPE_VISUAL_EFFECT, Visual};
use crate::game::party::membership::{ACTIVE, join_new_game};
use crate::game::party::selection::selection;
use crate::math::Vec2;
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_TYPE, HAS_DEATH_EFFECT, SET_FOLLOWER_STATE, SET_LOCAL_INT,
    SET_LOCAL_OBJECT,
};
use crate::test_support::events;
use crate::test_support::trace::Trace;

/// events_h's `EVENT_TYPE_DEATH`, as the recorder keeps it.
const EVENT_DEATH: i32 = 4;
/// The seconds of a world update in these tests' timelines.
const STEP: f64 = 0.5;
/// The appearance whose death plays at blend -3.0 (`cmp ax, 0x4E29` at 0x007AB1FA).
const SHORT_BLEND_APPEARANCE: i32 = 0x4E29;
/// The visual effects' row these tests' innate visuals show.
const CRUST: i32 = 77;

/// Table 102's row 3 (React 321, CastAnim 107) and table 103's row 1 (React 260): the death animations
/// `GetDeathAnimation` 0x005CA740 reads; each table has the other's row too (102's row 1, 103's row 3), so a read of
/// the wrong table shows.
const DEATH_ROWS: Tables = Tables {
    ints: &[
        (102, "React", 3, 321),
        (102, "CastAnim", 3, 107),
        (102, "React", 1, 322),
        (103, "React", 1, 260),
        (103, "React", 3, 261),
    ],
    ..Tables::NONE
};

/// The animation rows a death's first tick reads: Die (250) and Dead (3) of one state (2), Die going on to Dead, which
/// loops; 20 looping; 10 of the lying state (1).
const STEP_ROWS: Tables = Tables {
    ints: &[
        (0, "State", 250, 2),
        (0, "State", 3, 2),
        (0, "State", 10, 1),
        (0, "State", 20, 0),
        (0, "Type", 3, 1),
        (0, "Type", 20, 1),
        (0, "TransitionTo", 250, 3),
    ],
    ..Tables::NONE
};

/// The animation rows of a death's later ticks: Dead (3) and 21 looping in the lying state (1); 20 looping in state 0;
/// 30 played once in state 0.
const HOLD_ROWS: Tables = Tables {
    ints: &[
        (0, "Type", 3, 1),
        (0, "Type", 20, 1),
        (0, "Type", 21, 1),
        (0, "Type", 30, 0),
        (0, "State", 3, 1),
        (0, "State", 21, 1),
        (0, "State", 20, 0),
        (0, "State", 30, 0),
    ],
    ..Tables::NONE
};

/// apr_base's `BCanBleed` for `CCCreature::CanBleed` (0x006A3A30): appearance 1 reads 0, appearance 2 reads 1; any
/// other appearance has no row.
const BLEEDING: Tables = Tables {
    ints: &[
        (crate::TABLE_APPEARANCE, "BCanBleed", 1, 0),
        (crate::TABLE_APPEARANCE, "BCanBleed", 2, 1),
    ],
    ..Tables::NONE
};

/// apr_base's DecayBehaviour: appearance 2 keeps its corpse's physics controller (2); any other decays (0).
struct DecayRows;

impl Data for DecayRows {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        Some(if appearance == 2 { 2 } else { 0 })
    }
}

struct Recorder(std::collections::HashMap<String, Arc<Script>>);

impl Scripts for Recorder {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// "recorder": keeps its event's type as the local int "kind" and its creator as the local object "creator" on
/// OBJECT_SELF (GetCurrentEvent, GetEventType, GetEventCreator, SetLocalInt, SetLocalObject).
fn recorder() -> Recorder {
    let mut ops = Vec::new();
    for (get, name, store) in [
        (GET_EVENT_TYPE, "kind", SET_LOCAL_INT),
        (GET_EVENT_CREATOR, "creator", SET_LOCAL_OBJECT),
    ] {
        ops.push(Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        });
        ops.push(Op::Action { command: get, args: 1 });
        ops.push(Op::Const(Value::String(name.into())));
        ops.push(Op::SelfObject);
        ops.push(Op::Action {
            command: store,
            args: 3,
        });
    }
    ops.push(Op::Retn);
    Recorder([("recorder".to_owned(), Arc::new(Script::assemble("recorder", ops)))].into())
}

/// An event the recorder kept on its object: its type and creator.
#[derive(Debug, PartialEq)]
struct Heard {
    kind: i32,
    creator: u32,
}

/// The recorder's locals declared on `o`, as its template declares them.
fn declare_heard(w: &mut World, o: u32) {
    crate::test_support::declare_ints(w, o, &["kind"]);
    crate::test_support::declare_objects(w, o, &["creator"]);
}

/// The event the recorder kept on `o` since the last look, taken: the declared values put back, none where they stand.
fn heard(w: &mut World, o: u32) -> Vec<Heard> {
    let Some(x) = w.script_state_mut(o) else {
        return Vec::new();
    };
    let kind = x.locals.ints.declare("kind".into(), 0).unwrap_or(0);
    let creator = x.locals.objects.declare("creator".into(), OBJECT_INVALID);
    match creator {
        Some(creator) if kind != 0 => vec![Heard { kind, creator }],
        _ => Vec::new(),
    }
}

/// DEATH as the recorder keeps it, created by `creator`.
fn death_heard(creator: u32) -> Heard {
    Heard {
        kind: EVENT_DEATH,
        creator,
    }
}

/// The world's update of effects, as each object's update runs it, [`STEP`] seconds on, the recorder's script at hand.
fn tick(w: &mut World, data: Option<&dyn Data>) {
    w.clock_mut().now += STEP;
    rule_with(w, data, &mut recorder(), crate::game::effects::age::expire_effects);
}

/// A world with a killer and a living victim whose script is the recorder, both where their updates run.
fn victim() -> (World, u32, u32) {
    let mut w = World::default();
    let killer = drawn(&mut w, "");
    let v = drawn(&mut w, "recorder");
    declare_heard(&mut w, v);
    (w, killer, v)
}

/// A death effect (type 7) given to `c` as a script gives one (permanent, priority 5, script ints `ints`), through the
/// effects manager's add with [`DEATH_ROWS`]: what the holders' scripts printed.
fn give_death(w: &mut World, c: u32, ints: Vec<i32>) -> Vec<String> {
    rule(w, Some(&DEATH_ROWS), |f| {
        let mut e = crate::game::effects::record::new_effect(f.game.world, f.game.tables, TYPE_DEATH, c);
        e.duration_type = DURATION_PERMANENT;
        e.priority = 5;
        e.script.set_ints(ints);
        crate::game::effects::life::hold_effect(&mut f.game, c, e);
    })
    .1
}

/// The first death effect listed on `c`.
fn the_death(w: &World, c: u32) -> EffectData {
    list_of(w, c).iter().find(|e| e.kind == TYPE_DEATH).unwrap().clone()
}

/// An effect of `kind` and `duration_type` whose visual is made from [`CRUST`], with id `id`.
fn made_visual(kind: i32, duration_type: i32, c: u32, id: i32) -> EffectData {
    let mut e = held(kind, duration_type, 0, c, id);
    e.engine.set_ints(vec![0, 0, CRUST]);
    e.visual = Visual::Made;
    e
}

/// An effect of `kind` and `duration_type` with no visual made yet, its script row [`CRUST`].
fn unmade_visual(kind: i32, duration_type: i32, c: u32, id: i32) -> EffectData {
    let mut e = held(kind, duration_type, 0, c, id);
    e.script.set_ints(vec![CRUST]);
    e.visual = Visual::None;
    e
}

fn invalid(mut e: EffectData) -> EffectData {
    e.invalid = true;
    e
}

/// A living creature in its area with CREATURE_SPAWN_DEAD set to `value`.
fn spawned(value: i32) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.set_dead_for_test(c, false);
    w.script_state_mut(c)
        .unwrap()
        .locals
        .ints
        .insert(SPAWN_DEAD.into(), value);
    (w, c)
}

/// The engine's read of CREATURE_SPAWN_DEAD: its answer.
fn spawn_dead(w: &mut World, c: u32) -> bool {
    rule(w, None, |f| crate::game::effects::death::spawn_dead(&mut f.game, c)).0
}

/// The valid SimulateDeath effects of `c`.
fn simulated(w: &World, c: u32) -> Vec<EffectData> {
    let effects = list_of(w, c).iter();
    effects
        .filter(|e| e.kind == TYPE_SIMULATE_DEATH && !e.invalid)
        .cloned()
        .collect()
}

/// A SimulateDeath listed on `c` as a load lists it, with id `id`.
fn simulating(w: &mut World, c: u32, id: i32) {
    w.effects_mut(c)
        .unwrap()
        .push(held(TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0, c, id));
}

/// A square trigger of side 2 about the origin, and a living creature, active or not, standing in it, its regions
/// refreshed and its AI level chosen, the events so far drained.
fn in_a_trigger(active: bool) -> (World, u32, u32) {
    let (mut w, area) = world();
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.script_state_mut(trigger).unwrap().script = "plate".into();
    let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
    w.set_trigger_outlines(vec![(trigger, square.map(|(x, y)| Vec2::new(x, y)).to_vec())]);
    let c = creature(&mut w, area, 0, Vec3::new(0.5, 0.0, 0.0));
    w.set_dead_for_test(c, false);
    w.activity_mut(c).unwrap().active = active;
    refresh_trigger_membership(&mut w, c);
    update_ai_level(&mut w, c);
    events(&mut w);
    (w, c, trigger)
}

/// An active creature standing in a trigger ([`in_a_trigger`]).
fn standing_in_a_trigger() -> (World, u32, u32) {
    in_a_trigger(true)
}

/// The creature's health written to 0 by its stats' writer, which tells it (the health handler's death).
fn kill(w: &mut World, c: u32) {
    rule(w, None, |f| {
        crate::world::creature::life::set_property(
            &mut f.game,
            c,
            crate::game::combat::HEALTH,
            crate::game::combat::CURRENT,
            0.0,
        )
    });
}

/// The creature's health written above 0 by its stats' writer (the health handler's revive).
fn revive(w: &mut World, c: u32) {
    rule(w, None, |f| {
        crate::world::creature::life::set_property(
            &mut f.game,
            c,
            crate::game::combat::HEALTH,
            crate::game::combat::CURRENT,
            10.0,
        )
    });
}

/// The kinds of the events queued for `to`, in order.
fn kinds_for(w: &mut World, to: u32) -> Vec<i32> {
    events(w).into_iter().filter(|e| e.0 == to).map(|e| e.1).collect()
}

/// `HasDeathEffect(o, flag)`: the script's answer.
fn has_death_effect(w: &mut World, o: u32, flag: i32) -> i32 {
    match cmd(w, None, o, HAS_DEATH_EFFECT, &[Value::Object(o), Value::Int(flag)]).0[..] {
        [Value::Int(answer)] => answer,
        ref other => panic!("{other:?}"),
    }
}

/// When the death animation of a row is asked, the death sub-action shall immediately answer table 102's (sync) or
/// 103's (unsync) cell in CastAnim (the cast byte) or React, a 0 or missing cell being Die. [GetDeathAnimation
/// 0x005CA740: 0x005CA75C, 0x005CA775, 0x005CA796, 0x005CA79A; with no tables at all 0, 0x005CA751]
#[test]
fn the_death_animation_is_the_death_tables_cell_or_die() {
    const CELLS: Tables = Tables {
        ints: &[
            (102, "React", 3, 321),
            (102, "CastAnim", 3, 107),
            (102, "React", 4, 321),
            (103, "React", 3, 260),
            (103, "CastAnim", 3, 108),
            (103, "React", 5, 5),
            (103, "React", 6, -4),
            (103, "React", 7, 0),
            (103, "CastAnim", 8, 9),
        ],
        ..Tables::NONE
    };
    struct Case {
        case: &'static str,
        tables: Option<&'static Tables>,
        row: i32,
        unsync: bool,
        cast: bool,
        answer: i32,
    }
    #[rustfmt::skip]
    const CASES: [Case; 14] = [
        Case { case: "sync, React", tables: Some(&CELLS), row: 3, unsync: false, cast: false, answer: 321 },
        Case { case: "unsync, React", tables: Some(&CELLS), row: 3, unsync: true, cast: false, answer: 260 },
        Case { case: "sync, the cast byte's CastAnim", tables: Some(&CELLS), row: 3, unsync: false, cast: true, answer: 107 },
        Case { case: "unsync, the cast byte's CastAnim", tables: Some(&CELLS), row: 3, unsync: true, cast: true, answer: 108 },
        Case { case: "a positive cell is the answer", tables: Some(&CELLS), row: 5, unsync: true, cast: false, answer: 5 },
        Case { case: "a negative cell is the answer", tables: Some(&CELLS), row: 6, unsync: true, cast: false, answer: -4 },
        Case { case: "a 0 cell is Die", tables: Some(&CELLS), row: 7, unsync: true, cast: false, answer: DIE_ANIMATION },
        Case { case: "a cell of the other column only is Die", tables: Some(&CELLS), row: 8, unsync: true, cast: false, answer: DIE_ANIMATION },
        Case { case: "a row with no cell is Die", tables: Some(&CELLS), row: 9, unsync: true, cast: false, answer: DIE_ANIMATION },
        Case { case: "the sync table without the unsync row is Die", tables: Some(&CELLS), row: 5, unsync: false, cast: false, answer: DIE_ANIMATION },
        Case { case: "a deathblow's cast without CastAnim is Die, not React", tables: Some(&CELLS), row: 4, unsync: false, cast: true, answer: DIE_ANIMATION },
        Case { case: "no table at hand is Die", tables: Some(&Tables::NONE), row: 1, unsync: false, cast: true, answer: DIE_ANIMATION },
        Case { case: "no tables at all answer 0, sync", tables: None, row: 3, unsync: false, cast: false, answer: 0 },
        Case { case: "no tables at all answer 0, unsync cast", tables: None, row: 3, unsync: true, cast: true, answer: 0 },
    ];
    for Case {
        case,
        tables,
        row,
        unsync,
        cast,
        answer,
    } in CASES
    {
        let data = tables.map(|t| t as &dyn Data);
        assert_eq!(get_death_animation(data, row, unsync, cast), answer, "{case}");
    }
}

/// When a death effect is applied, the effects manager shall immediately make it of the death duration (6) and of
/// animation priority 999, whatever it was given. [ApplyDeathEffectHandler 0x007A12E0: 0x007A131F, 0x007A1326]
#[test]
fn an_applied_death_is_of_the_death_duration_and_priority_999() {
    // (case, how the death is given)
    const CASES: [(&str, fn(&mut World, u32)); 2] = [
        ("a script's permanent death of priority 5", |w, c| {
            _ = give_death(w, c, vec![3, 1])
        }),
        ("the creature's own at health 0", |w, c| {
            rule(w, None, |f| {
                crate::game::effects::death::apply_death_effect(&mut f.game, c)
            })
            .0
        }),
    ];
    for (case, give) in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        give(&mut w, c);
        let e = the_death(&w, c);
        assert_eq!(
            (e.duration_type, e.priority),
            (DURATION_DEATH, DEATH_PRIORITY),
            "{case}"
        );
    }
}

/// When a death effect is applied, the effects manager shall immediately take as its animation its row's (script int 0)
/// React in the sync table when its script int 1 is not 0, else in the unsync one. [ApplyDeathEffectHandler 0x007A12E0:
/// 0x007A132D-0x007A1358; GetDeathAnimation 0x005CA740]
#[test]
fn an_applied_deaths_animation_is_its_rows_react() {
    struct Case {
        case: &'static str,
        ints: &'static [i32],
        animation: i32,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "a sync death, table 102", ints: &[3, 1], animation: 321 },
        Case { case: "an unsync death, table 103", ints: &[3, 0], animation: 261 },
        Case { case: "any int 1 but 0 is sync", ints: &[1, 2], animation: 322 },
        Case { case: "a row with no cell is Die", ints: &[5, 0], animation: DIE_ANIMATION },
    ];
    for Case { case, ints, animation } in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        give_death(&mut w, c, ints.to_vec());
        assert_eq!(the_death(&w, c).animation, animation, "{case}");
    }
}

/// When a death effect is applied, the effects manager shall immediately set its engine int 3, which a save writes, to
/// 1 when its script int 1 is 0 (an unsync death), and write none for a sync one. [ApplyDeathEffectHandler 0x007A12E0:
/// 0x007A135D, JZ 0x007A1369; GetInteger 0x00A5A220 reads a missing int as 0]
#[test]
fn an_unsync_death_is_marked_in_its_engine_int_3() {
    struct Case {
        case: &'static str,
        give: fn(&mut World, u32),
        int3: Option<i32>,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "int 1 is 0", give: |w, c| _ = give_death(w, c, vec![3, 0]), int3: Some(1) },
        Case { case: "int 1 is missing", give: |w, c| _ = give_death(w, c, vec![3]), int3: Some(1) },
        Case { case: "the creature's own, int 0 alone", give: |w, c| rule(w, None, |f| crate::game::effects::death::apply_death_effect(&mut f.game, c)).0, int3: Some(1) },
        Case { case: "a sync death", give: |w, c| _ = give_death(w, c, vec![3, 1]), int3: None },
    ];
    for Case { case, give, int3 } in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        give(&mut w, c);
        assert_eq!(the_death(&w, c).engine.ints().get(3).copied(), int3, "{case}");
    }
}

/// When the host asks how a creature's death is shown, the effects holder shall immediately answer its first valid
/// death effect's animation and whether it is sync: engine int 3 not 1 and script int 1 not 0. [ExecuteEffect
/// 0x007AAC10, its GetInteger(3) at 0x007AB1B7; ApplyDeathEffectHandler 0x007A12E0]
#[test]
fn a_deaths_show_is_its_animation_and_whether_it_is_sync() {
    // (case, how the death is given by the attacker to the target, the answer)
    type Give = fn(&mut World, u32, u32);
    struct Case {
        case: &'static str,
        give: Give,
        answer: Option<(i32, bool)>,
    }
    #[rustfmt::skip]
    const CASES: [Case; 6] = [
        Case { case: "a deathblow with a row is sync", give: |w, a, t| deathblow(w, a, t, 3, 0), answer: Some((321, true)) },
        Case { case: "a deathblow without a row is unsync", give: |w, a, t| deathblow(w, a, t, 0, 0), answer: Some((260, false)) },
        Case { case: "a blow at a large creature's spot is unsync", give: |w, a, t| deathblow(w, a, t, 3, 1), answer: Some((321, false)) },
        Case { case: "a death from before the handler's mark is told by int 1", give: |w, _, t| kept_death(w, t), answer: Some((250, false)) },
        Case { case: "an invalid death answers none", give: |w, _, t| invalid_death(w, t), answer: None },
        Case { case: "no death answers none", give: |_, _, _| {}, answer: None },
    ];
    for Case { case, give, answer } in CASES {
        let mut w = World::default();
        let attacker = drawn(&mut w, "");
        let target = drawn(&mut w, "keeper");
        give(&mut w, attacker, target);
        assert_eq!(death_shown(&w, target), answer, "{case}");
    }
}

/// A deathblow's kill with the death tables at hand.
fn deathblow(w: &mut World, attacker: u32, target: u32, row: i32, placement: i32) {
    rule(w, Some(&DEATH_ROWS), |f| {
        crate::game::effects::death::deathblow_death(&mut f.game, attacker, target, row, placement)
    });
}

/// A death effect a save of an older Paragon keeps: animation 250, script int 0 alone, no engine int 3.
fn kept_death(w: &mut World, c: u32) {
    let script = DataArrays::from(Lists {
        ints: vec![1],
        ..Lists::default()
    });
    let death = EffectData {
        kind: TYPE_DEATH,
        animation: 250,
        script,
        ..EffectData::default()
    };
    w.effects_mut(c).unwrap().push(death);
}

/// A death effect listed invalid.
fn invalid_death(w: &mut World, c: u32) {
    w.effects_mut(c)
        .unwrap()
        .push(invalid(held(TYPE_DEATH, DURATION_DEATH, 0, c, 1)));
}

/// When the host asks where a death places its creature, the effects holder shall immediately answer none for a
/// creature with no valid death effect or with an unsync one. [PlayEffectOneShotPlaced 0x007A7290 is the sync death's
/// alone; SyncEffectPlacement 0x007A6DA0]
#[test]
fn an_unsync_death_places_its_creature_nowhere() {
    let (mut w, killer, v) = victim();
    assert_eq!(death_placement(&w, &DEATH_ROWS, v), None, "no death effect");
    apply_by(&mut w, None, killer, v, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    assert_eq!(death_placement(&w, &DEATH_ROWS, v), None, "an unsync death");
}

/// When a deathblow kills, the effects holder shall immediately apply to the target a death effect created by the
/// attacker, its script ints the row and 1, or 1 and 0 without a row. [CommandDeathBlow's start 0x00745E10:
/// 0x007461A6-0x00746234]
#[test]
fn a_deathblow_applies_a_death_created_by_the_attacker() {
    struct Case {
        case: &'static str,
        row: i32,
        ints: &'static [i32],
    }
    const CASES: [Case; 2] = [
        Case {
            case: "with a row",
            row: 3,
            ints: &[3, 1],
        },
        Case {
            case: "without a row",
            row: 0,
            ints: &[1, 0],
        },
    ];
    for Case { case, row, ints } in CASES {
        let mut w = World::default();
        let attacker = drawn(&mut w, "");
        let target = drawn(&mut w, "keeper");
        let log = rule(&mut w, Some(&DEATH_ROWS), |f| {
            crate::game::effects::death::deathblow_death(&mut f.game, attacker, target, row, 0)
        })
        .1;
        assert_eq!(
            log.first().map(String::as_str),
            Some(APPLY_EFFECT),
            "{case}: APPLY_EFFECT"
        );
        let e = the_death(&w, target);
        assert_eq!(
            (e.creator, e.script.ints(), e.invalid),
            (attacker, ints, false),
            "{case}"
        );
    }
}

/// When a creature's health reaches 0, the effects holder shall immediately apply to it a death effect of its own (its
/// creator), script int 0 alone at 1, its APPLY_EFFECT run. [SEffectsHolder::ApplyDeathEffect 0x007A1A40: 0x007A1AB4;
/// OnHealthChanged 0x006BC4B0 at 0x006BC512]
#[test]
fn health_reaching_0_applies_the_creatures_own_death() {
    let (mut w, c) = holder("keeper");
    write_health(&mut w, c, 20.0);
    let log = write_health(&mut w, c, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"]);
    let death = the_death(&w, c);
    assert_eq!(
        (death.creator, death.script.ints(), death.invalid),
        (c, &[1][..], false)
    );
}

/// If a holder lists a valid death-duration effect, then the effects manager shall immediately list another
/// death-duration effect invalid, with no apply and no event. [EffectsManager::AddEffect 0x007A1920: 0x007A1975,
/// CollectMatchingEffects 0x00A64950 at 0x007A19A3, 0x007A19F0, 0x007A19FA]
#[test]
fn a_second_death_duration_effect_is_listed_invalid_unapplied() {
    // (case, what the holder is given first, the second effect given: what the scripts printed, whether it is applied)
    type Give = fn(&mut World, u32) -> Vec<String>;
    struct Case {
        case: &'static str,
        first: Give,
        second: Give,
        applied: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 5] = [
        Case { case: "a second death", first: apply_death_kind, second: apply_death_kind, applied: false },
        Case { case: "another type of the death duration", first: |w, c| hold(w, c, 1014, DURATION_DEATH), second: |w, c| hold(w, c, 1015, DURATION_DEATH), applied: false },
        Case { case: "a second deathblow", first: blow, second: blow, applied: false },
        Case { case: "another duration beside a death", first: |w, c| hold(w, c, 1014, DURATION_DEATH), second: |w, c| hold(w, c, 1015, DURATION_PERMANENT), applied: true },
        Case { case: "a death listed invalid does not count", first: refused_death, second: apply_death_kind, applied: true },
    ];
    for Case {
        case,
        first,
        second,
        applied,
    } in CASES
    {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        first(&mut w, c);
        let log = second(&mut w, c);
        assert_eq!(
            log.first().map(String::as_str) == Some(APPLY_EFFECT),
            applied,
            "{case}: {log:?}"
        );
        let last = list_of(&w, c).iter().last().unwrap().invalid;
        assert_eq!(last, !applied, "{case}: listed, invalid unless applied");
    }
}

/// `ApplyEffectOnObject` of a death effect on `c` by itself: what the scripts printed.
fn apply_death_kind(w: &mut World, c: u32) -> Vec<String> {
    apply_kind(w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0)
}

/// An effect of `kind` and `duration_type` handed to `c` by the effects manager's add: what the scripts printed.
fn hold(w: &mut World, c: u32, kind: i32, duration_type: i32) -> Vec<String> {
    let id = list_of(w, c).iter().count() as i32 + 1;
    rule(w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, held(kind, duration_type, 0, c, id))
    })
    .1
}

/// A deathblow on `c` by a second creature: what the scripts printed.
fn blow(w: &mut World, c: u32) -> Vec<String> {
    let attacker = drawn(w, "");
    rule(w, None, |f| {
        crate::game::effects::death::deathblow_death(&mut f.game, attacker, c, 3, 0)
    })
    .1
}

/// A death the holder's script refuses (its script made the rejecter for the apply, then the keeper again).
fn refused_death(w: &mut World, c: u32) -> Vec<String> {
    w.script_state_mut(c).unwrap().script = "rejecter".into();
    let log = apply_death_kind(w, c);
    w.script_state_mut(c).unwrap().script = "keeper".into();
    log
}

/// If the holder's script marks its death effect invalid in APPLY_EFFECT, then the effects manager shall immediately
/// refuse it: no innate visual stopped, no death animation queued, no dying begun. [ApplyDeathEffectHandler 0x007A12E0,
/// the test at 0x007A137B]
#[test]
fn a_death_its_script_refuses_stops_nothing_and_queues_nothing() {
    let (mut w, c) = holder("rejecter");
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    assert_eq!(held_pictures(&w, c).len(), 1);
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"]);
    assert_eq!(listed(&w, c)[1], (TYPE_DEATH, true));
    assert_eq!(deaths(&w, c), 0);
    assert_eq!(held_pictures(&w, c).len(), 1, "the innate visual is not stopped");
    assert!(!animation_queued(&w, c));
    assert!(w.deaths().dying.is_empty(), "no dying begun");
}

/// When a script applies a death effect to an immortal creature, the creature shall immediately be made mortal, its
/// health's minimum 0. [ApplyEffectOnObject 0x0065CA20]
#[test]
fn a_death_makes_an_immortal_creature_mortal() {
    // (case, how the creature is made immortal)
    const CASES: [(&str, fn(&mut World, u32)); 2] = [
        ("by SetImmortal", |w, c| {
            crate::world::creature::immortal::set_immortal(w, c, 1)
        }),
        ("by its immortal word", |w, c| {
            w.standing_mut(c).unwrap().protection.immortal = 1
        }),
    ];
    for (case, immortal) in CASES {
        let (mut w, killer, v) = victim();
        immortal(&mut w, v);
        apply_by(&mut w, None, killer, v, TYPE_DEATH, DURATION_PERMANENT, 0.0);
        assert_eq!(crate::world::creature::immortal::is_immortal(&w, v), 0, "{case}");
        let minimum = w.properties(v).unwrap().minimum_current(crate::game::combat::HEALTH);
        assert_eq!(minimum, 0.0, "{case}");
    }
}

/// When a death effect stands on its holder, the effects manager shall immediately queue in front its static
/// ExecuteEffect with no data, the queue and the command under way dropped. [ApplyDeathEffectHandler 0x007A12E0 at
/// 0x007A13EC, QueueEffectAnimation 0x006977C0, QueueExecuteEffect 0x00695F20 (data for an instant one alone,
/// 0x00695F71)]
#[test]
fn a_standing_death_queues_its_execute_effect_alone() {
    // (case, the holder given the death)
    const CASES: [(&str, fn(&mut World) -> u32); 2] = [("a creature busy waiting", busy), ("a placeable", placeable)];
    for (case, make) in CASES {
        let mut w = World::default();
        // commands.gda's add behaviour of ExecuteEffect (row 32: a hard clear), which `QueueExecuteEffect` reads.
        crate::test_support::install_scripts(
            &mut w,
            crate::test_support::NoScript,
            Some(&crate::game::commands::queue::CommandsGda),
        );
        let killer = drawn(&mut w, "");
        let h = make(&mut w);
        apply_by(&mut w, None, killer, h, TYPE_DEATH, DURATION_PERMANENT, 0.0);
        let o = w.orders(h).unwrap();
        assert!(
            w.orders(h).unwrap().current.is_none(),
            "{case}: the command under way dropped"
        );
        let queued: Vec<_> = o
            .commands
            .iter()
            .map(|c| (c.kind, c.is_static, c.ints.len() + c.objects.len()))
            .collect();
        assert_eq!(queued, [(EXECUTE_EFFECT, true, 0)], "{case}");
    }
}

/// A creature waiting, with a second wait queued.
fn busy(w: &mut World) -> u32 {
    let c = drawn(w, "keeper");
    for _ in 0..2 {
        let wait = CommandData {
            kind: WAIT,
            floats: vec![1.0],
            ..Default::default()
        };
        w.add_command(c, wait);
    }
    w.start_next(c, &crate::game::NoTables);
    c
}

/// A placeable of health 10 whose script is the keeper.
fn placeable(w: &mut World) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.script_state_mut(p).unwrap().script = "keeper".into();
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = 10;
    }
    p
}

/// After a death effect stands on a holder, the death sub-action shall at each of its updates bring its health back to
/// 0, the apply itself writing none. [ExecuteEffect 0x007AAC10: 0x007AB313-0x007AB33B, slots 0x120 and 0x124]
#[test]
fn a_dying_holders_health_is_brought_to_0_at_each_update() {
    struct Case {
        case: &'static str,
        make: fn(&mut World) -> u32,
        dead: fn(&World, u32) -> bool,
        heal: fn(&mut World, u32),
    }
    #[rustfmt::skip]
    const CASES: [Case; 2] = [
        Case { case: "a creature", make: |w| drawn(w, "keeper"), dead: |w, c| w.is_dead(c), heal: |w, c| w.set_dead_for_test(c, false) },
        Case { case: "a placeable", make: placeable, dead: |w, p| w.health_of(p) == 0, heal: |w, p| if let Some(h) = w.placeable_mut(p) { h.durability.health = 10 } },
    ];
    for Case { case, make, dead, heal } in CASES {
        let mut w = World::default();
        let killer = drawn(&mut w, "");
        let h = make(&mut w);
        apply_by(&mut w, None, killer, h, TYPE_DEATH, DURATION_PERMANENT, 0.0);
        assert!(!dead(&w, h), "{case}: the apply writes no health");
        tick(&mut w, None);
        assert!(dead(&w, h), "{case}: the first update writes it");
        heal(&mut w, h);
        tick(&mut w, None);
        assert!(dead(&w, h), "{case}: a healed holder is brought down again");
    }
}

/// When a dying holder's step runs out, the death sub-action shall at that update run EVENT_TYPE_DEATH (4) once on the
/// holder's script, created by the death effect's creator. [ExecuteEffect 0x007AAC10: 0x007AB417, 0x007AB461, the
/// creator +0x40 at 0x007AB469, RunEventScript at 0x007AB485; the step the host's clip, `play_death`]
#[test]
fn death_runs_once_at_the_update_the_step_runs_out() {
    // (case, how the killer gives the victim its death: the holder and DEATH's creator, the clip's seconds, the update
    // DEATH runs at)
    type Give = fn(&mut World, u32, u32) -> (u32, u32);
    struct Case {
        case: &'static str,
        give: Give,
        clip: f32,
        at: usize,
    }
    #[rustfmt::skip]
    const CASES: [Case; 5] = [
        Case { case: "a script's death", give: |w, k, v| (scripted_death(w, k, v), k), clip: 1.5, at: 3 },
        Case { case: "a deathblow's", give: |w, k, v| (deathblow_on(w, k, v), k), clip: 1.0, at: 2 },
        Case { case: "the creature's own", give: |w, _, v| (own_death(w, v), v), clip: 0.5, at: 1 },
        Case { case: "a clip of no length is out at the next update", give: |w, k, v| (scripted_death(w, k, v), k), clip: 0.0, at: 1 },
        Case { case: "a placeable's", give: |w, k, _| (placeable_death(w, k), k), clip: 1.0, at: 2 },
    ];
    for Case { case, give, clip, at } in CASES {
        let (mut w, killer, v) = victim();
        let (h, creator) = give(&mut w, killer, v);
        let trace = Trace::run(
            &mut w,
            |w| heard(w, h),
            |w| play_death(w, h, clip),
            6,
            |w| tick(w, None),
        );
        trace.within_updates(at, at, &death_heard(creator));
        assert_eq!(trace.count(&death_heard(creator)), 1, "{case}: once");
    }
}

fn scripted_death(w: &mut World, killer: u32, v: u32) -> u32 {
    apply_by(w, None, killer, v, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    v
}

fn deathblow_on(w: &mut World, killer: u32, v: u32) -> u32 {
    rule(w, None, |f| {
        crate::game::effects::death::deathblow_death(&mut f.game, killer, v, 0, 0)
    });
    v
}

fn own_death(w: &mut World, v: u32) -> u32 {
    rule(w, None, |f| {
        crate::game::effects::death::apply_death_effect(&mut f.game, v)
    });
    v
}

fn placeable_death(w: &mut World, killer: u32) -> u32 {
    let p = placeable(w);
    w.script_state_mut(p).unwrap().script = "recorder".into();
    declare_heard(w, p);
    apply_by(w, None, killer, p, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    p
}

/// When DEATH runs on a holder, the death sub-action shall immediately mark its death effect, so that HasDeathEffect
/// with its int above 0 answers 1. [ExecuteEffect 0x007AAC10: SetFlag(3, 1) at 0x007AB42A; HasDeathEffect 0x00668A20 at
/// 0x00668B89, HasTopDeathEffect 0x0079F4A0]
#[test]
fn death_marks_the_death_effect_for_has_death_effect() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    play_death(&mut w, v, 0.0);
    assert_eq!(
        (has_death_effect(&mut w, v, 0), has_death_effect(&mut w, v, 1)),
        (1, 0),
        "before DEATH"
    );
    tick(&mut w, None);
    assert_eq!(heard(&mut w, v), [death_heard(killer)]);
    assert_eq!(
        (has_death_effect(&mut w, v, 0), has_death_effect(&mut w, v, 1)),
        (1, 1),
        "after DEATH"
    );
}

/// If a dying holder's ExecuteEffect is cleared before its DEATH, then the death sub-action shall never run DEATH until
/// the command begins again. [ExecuteEffect 0x007AAC10 is sub-action 51 of command 32, added at its start 0x00742B70]
#[test]
fn a_death_whose_command_is_cleared_waits_for_it() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    w.start_next(v, &crate::game::NoTables);
    tick(&mut w, None);
    w.clear_all_commands(&crate::game::NoTables, v);
    w.clock_mut().now += 10.0;
    for _ in 0..4 {
        tick(&mut w, None);
    }
    assert!(heard(&mut w, v).is_empty(), "no DEATH with its command gone");
}

/// When a waiting death's ExecuteEffect begins again, the death sub-action shall immediately hand the host the death to
/// play again, whose clip then times its DEATH. [the creature's update queues 32 again for the death on top 0x006BE6FF;
/// ExecuteEffect 0x007AAC10, its first tick 0x007AACD3-0x007AB30B]
#[test]
fn a_waiting_deaths_command_begun_again_restarts_its_step() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    w.start_next(v, &crate::game::NoTables);
    tick(&mut w, None);
    w.clear_all_commands(&crate::game::NoTables, v);
    tick(&mut w, None);
    assert!(update_execute_effect(&mut w, v), "the command queued again");
    w.start_next(v, &crate::game::NoTables);
    assert_eq!(w.told_on::<crate::game::effects::death::DeathRestart>(), [v]);
    w.forget_told_on::<crate::game::effects::death::DeathRestart>();
    let trace = Trace::run(&mut w, |w| heard(w, v), |w| play_death(w, v, 1.0), 3, |w| tick(w, None));
    trace.within_updates(2, 2, &death_heard(killer));
}

/// After a holder's DEATH has run, the death sub-action shall never run it again, though its ExecuteEffect is cleared
/// and begun again. [ExecuteEffect 0x007AAC10: flag 3 read at 0x007AB3BD-0x007AB3D6 holds DEATH back at 0x007AB40F]
#[test]
fn death_runs_no_second_time_for_a_command_begun_again() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    w.start_next(v, &crate::game::NoTables);
    play_death(&mut w, v, 0.0);
    tick(&mut w, None);
    assert_eq!(heard(&mut w, v), [death_heard(killer)], "DEATH ran");
    w.clear_all_commands(&crate::game::NoTables, v);
    assert!(update_execute_effect(&mut w, v));
    w.start_next(v, &crate::game::NoTables);
    assert!(
        w.told_on::<crate::game::effects::death::DeathRestart>().is_empty() && w.deaths().dying.is_empty(),
        "nothing waits"
    );
    w.clock_mut().now += 10.0;
    tick(&mut w, None);
    assert!(heard(&mut w, v).is_empty());
}

/// If a dying holder's update is held when its step runs out, then the death sub-action shall run DEATH at the holder's
/// first update after. [ExecuteEffect 0x007AAC10 runs in the holder's own update, the tick 0x007AB313]
#[test]
fn a_held_holders_death_runs_at_its_first_update_after() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    play_death(&mut w, v, 0.5);
    w.insert_frozen(v);
    tick(&mut w, None);
    tick(&mut w, None);
    assert!(heard(&mut w, v).is_empty(), "held: no DEATH");
    w.remove_frozen(v);
    tick(&mut w, None);
    assert_eq!(heard(&mut w, v), [death_heard(killer)]);
}

/// When DEATH runs on a selected party member, the death sub-action shall immediately deselect it, control passing on;
/// until then the member stays selected. [ExecuteEffect 0x007AAC10 after its event, CCParty::Deselect 0x00639DB0]
#[test]
fn a_dying_member_stays_selected_until_its_death_runs() {
    let mut w = World::default();
    let hero = w.hero();
    w.party_state_mut().selection.put(&[]);
    join_new_game(&mut w);
    let friend = w.add(ObjectType::Creature, "friend", "", w.module(), Vec3::ZERO);
    cmd(
        &mut w,
        None,
        hero,
        SET_FOLLOWER_STATE,
        &[Value::Object(friend), Value::Int(ACTIVE)],
    );
    assert_eq!(selection(&w), [hero]);
    rule(&mut w, None, |f| {
        crate::game::effects::death::apply_death_effect(&mut f.game, hero)
    });
    play_death(&mut w, hero, 1.0);
    tick(&mut w, None);
    assert!(w.is_dead(hero));
    assert_eq!(selection(&w), [hero], "still selected through the fall");
    tick(&mut w, None);
    assert_eq!(selection(&w), [friend]);
}

/// When DEATH runs on a creature, the death sub-action shall immediately hand the host its physics body to release,
/// unless its appearance's DecayBehaviour is 2. [ExecuteEffect 0x007AAC10: GetDecayBehaviour 0x006A3A80 at 0x007AB5BA,
/// JZ 0x007AB5C2, DestroyPhysicsController 0x007AB5CA]
#[test]
fn death_releases_the_creatures_physics_body_unless_its_decay_keeps_it() {
    struct Case {
        case: &'static str,
        appearance: i32,
        released: bool,
    }
    const CASES: [Case; 2] = [
        Case {
            case: "a corpse that decays",
            appearance: 1,
            released: true,
        },
        Case {
            case: "DecayBehaviour 2",
            appearance: 2,
            released: false,
        },
    ];
    for Case {
        case,
        appearance,
        released,
    } in CASES
    {
        let (mut w, _, v) = victim();
        w.model_state_mut(v).unwrap().appearance = appearance;
        rule(&mut w, None, |f| {
            crate::game::effects::death::apply_death_effect(&mut f.game, v)
        });
        play_death(&mut w, v, 1.0);
        tick(&mut w, Some(&DecayRows));
        assert!(
            w.told_on::<crate::game::effects::death::PhysicsReleased>().is_empty(),
            "{case}: not before DEATH"
        );
        tick(&mut w, Some(&DecayRows));
        assert_eq!(
            w.told_on::<crate::game::effects::death::PhysicsReleased>().contains(&v),
            released,
            "{case}"
        );
    }
}

/// A death's first tick as a row: the death effect's animation, whether it is sync, whether its flag 0 is set, the
/// creature's appearance, the death effect's flags, the creature's next animation and the answer.
struct Step {
    case: &'static str,
    animation: i32,
    sync: bool,
    flag: bool,
    appearance: i32,
    flags: i32,
    current: i32,
    answer: Option<(i32, DeathPlay)>,
}

/// When the host asks a death's first tick, the death sub-action shall immediately answer its row and play: Loop for a
/// looping row, else Held for flag 0, else Sync, else Once (OnceShort for 0x4E29). [ExecuteEffect 0x007AAC10:
/// 0x007AB18C-0x007AB30B; SkipToStateLoop 0x00696060 at 0x007AACFD; Dead at 0x007AB09F]
#[test]
fn a_deaths_first_tick_plays_its_row_by_loop_flag_sync_and_appearance() {
    use DeathPlay::{Held, Loop, Once, OnceShort, Sync};
    const UNSYNC: bool = false;
    const SYNC: bool = true;
    const NO_FLAG: bool = false;
    const FLAG: bool = true;
    #[rustfmt::skip]
    const CASES: [Step; 8] = [
        Step { case: "a standing creature plays its row once", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: 0, flags: 0, current: 1, answer: Some((250, Once)) },
        Step { case: "the short-blend appearance plays it short", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: SHORT_BLEND_APPEARANCE, flags: 0, current: 1, answer: Some((250, OnceShort)) },
        Step { case: "a creature already in the row's state goes to its loop", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: 0, flags: 0, current: 3, answer: Some((3, Loop)) },
        Step { case: "a sync death plays placed", animation: 250, sync: SYNC, flag: NO_FLAG, appearance: 0, flags: 0, current: 1, answer: Some((250, Sync)) },
        Step { case: "flag 0 plays no row, the state not skipped", animation: 250, sync: UNSYNC, flag: FLAG, appearance: 0, flags: 0, current: 3, answer: Some((250, Held)) },
        Step { case: "a looping row comes before flag 0", animation: 20, sync: UNSYNC, flag: FLAG, appearance: 0, flags: 0, current: 1, answer: Some((20, Loop)) },
        Step { case: "effects disabling movement over a lying row show Dead", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: 0, flags: 1, current: 10, answer: Some((DEAD, Loop)) },
        Step { case: "disabling effects over a standing row change nothing", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: 0, flags: 1, current: 1, answer: Some((250, Once)) },
    ];
    for Step {
        case,
        animation,
        sync,
        flag,
        appearance,
        flags,
        current,
        answer,
    } in CASES
    {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        w.model_state_mut(c).unwrap().appearance = appearance;
        w.effects_mut(c)
            .unwrap()
            .push(first_tick_death(animation, sync, flag, flags));
        assert_eq!(death_step(&mut w, &STEP_ROWS, c, current), answer, "{case}");
    }
    let mut w = World::default();
    let c = drawn(&mut w, "");
    assert_eq!(death_step(&mut w, &STEP_ROWS, c, 1), None, "no death effect");
    invalid_death(&mut w, c);
    assert_eq!(death_step(&mut w, &STEP_ROWS, c, 1), None, "an invalid death");
}

/// A death effect as a death's first tick reads it.
fn first_tick_death(animation: i32, sync: bool, flag0: bool, flags: i32) -> EffectData {
    let mut death = EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        animation,
        flags,
        ..EffectData::default()
    };
    if sync {
        death.engine.set_ints(vec![0, 0, 0, 0]);
        death.script.set_ints(vec![5, 1]);
    } else {
        death.engine.set_ints(vec![0, 0, 0, 1]);
    }
    if flag0 {
        death.engine.set_flags(vec![1]);
    }
    death
}

/// When a death's first tick plays Held, the death sub-action shall immediately clear the effect's flag 0, so the next
/// first tick plays its row. [ExecuteEffect 0x007AAC10: 0x007AB24E-0x007AB26C]
#[test]
fn a_held_first_tick_clears_the_flag_for_the_next() {
    let mut w = World::default();
    let c = drawn(&mut w, "");
    w.effects_mut(c).unwrap().push(first_tick_death(250, false, true, 0));
    assert_eq!(death_step(&mut w, &STEP_ROWS, c, 3), Some((250, DeathPlay::Held)));
    assert_eq!(
        death_step(&mut w, &STEP_ROWS, c, 1),
        Some((250, DeathPlay::Once)),
        "the flag cleared"
    );
}

/// A living creature with its own death applied, on top, and its ExecuteEffect (32) under way, shown.
fn dying_shown() -> (World, u32) {
    let (mut w, c) = spawned(0);
    rule(&mut w, None, |f| {
        crate::game::effects::death::apply_death_effect(&mut f.game, c)
    });
    w.start_next(c, &crate::game::NoTables);
    assert!(executing_effect(&w, c));
    (w, c)
}

/// As [`dying_shown`], the creature not shown.
fn dying_hidden() -> (World, u32) {
    let (mut w, c) = dying_shown();
    w.model_state_mut(c).unwrap().scene = crate::world::objects::scene::Scene::gone();
    (w, c)
}

fn dying_cleared() -> (World, u32) {
    let (mut w, c) = dying_hidden();
    w.clear_all_commands(&crate::game::NoTables, c);
    (w, c)
}

/// An unseen creature whose top effect is a permanent one of priority 5, shown by its ExecuteEffect.
fn other_top() -> (World, u32) {
    let (mut w, c) = spawned(0);
    w.effects_mut(c).unwrap().push(EffectData {
        kind: crate::game::effects::LAST_NATIVE + 1,
        duration_type: DURATION_PERMANENT,
        priority: 5,
        animation: 20,
        ..EffectData::default()
    });
    let execute = CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..Default::default()
    };
    w.add_command(c, execute);
    w.start_next(c, &crate::game::NoTables);
    w.model_state_mut(c).unwrap().scene = crate::world::objects::scene::Scene::gone();
    (w, c)
}

/// The dying creature's death effect made invalid after it was listed.
fn invalid_top_of((mut w, c): (World, u32)) -> (World, u32) {
    let effects = w.effects_mut(c).unwrap();
    effects
        .iter_mut()
        .find(|e| e.duration_type == DURATION_DEATH)
        .unwrap()
        .invalid = true;
    (w, c)
}

/// While its top death is shown by its ExecuteEffect, the death sub-action shall at each tick play Dead over a looping
/// row not of the lying state, or, unseen, over any row but Dead. [ExecuteEffect 0x007AAC10: 0x007AB313, 0x007AB351,
/// 0x007AB363, 0x007AB38A, 0x007AB38F]
#[test]
fn a_dying_creature_has_dead_played_over_a_standing_loop_or_while_unseen() {
    struct Hold {
        case: &'static str,
        make: fn() -> (World, u32),
        playing: i32,
        holds: bool,
    }
    #[rustfmt::skip]
    const CASES: [Hold; 11] = [
        Hold { case: "a loop outside the lying state", make: dying_shown, playing: 20, holds: true },
        Hold { case: "a loop of the lying state is left", make: dying_shown, playing: 21, holds: false },
        Hold { case: "a one-shot row is left", make: dying_shown, playing: 30, holds: false },
        Hold { case: "Dead itself is left", make: dying_shown, playing: DEAD, holds: false },
        Hold { case: "unseen, a lying loop", make: dying_hidden, playing: 21, holds: true },
        Hold { case: "unseen, a one-shot row", make: dying_hidden, playing: 30, holds: true },
        Hold { case: "unseen, Dead itself is left", make: dying_hidden, playing: DEAD, holds: false },
        Hold { case: "the command cleared, nothing", make: dying_cleared, playing: 20, holds: false },
        Hold { case: "a top of another duration, nothing", make: other_top, playing: 20, holds: false },
        Hold { case: "a top death made invalid still holds", make: || invalid_top_of(dying_shown()), playing: 20, holds: true },
        Hold { case: "a top death made invalid, unseen", make: || invalid_top_of(dying_hidden()), playing: 30, holds: true },
    ];
    for Hold {
        case,
        make,
        playing,
        holds,
    } in CASES
    {
        let (mut w, c) = make();
        assert_eq!(
            execute_effect_holds_dead(&mut w, &HOLD_ROWS, c, playing),
            holds,
            "{case}"
        );
    }
}

/// When a creature dies or begins to play dead, the effects holder shall immediately hand the host one death notice for
/// it, and none for a death under a held simulated death. [SEffectsHolder_OnDeath 0x006B3620: 0x006B3629-0x006B365E;
/// from OnHealthChanged 0x006BC561 unless HasSimulateDeath 0x0079FD80, ApplyEffect 0x007A0E30, ApplySpawnDead
/// 0x006BF816]
#[test]
fn a_death_hands_the_host_one_death_notice() {
    struct Case {
        case: &'static str,
        happen: fn(&mut World, u32),
        notices: usize,
    }
    #[rustfmt::skip]
    const CASES: [Case; 6] = [
        Case { case: "health reaching 0", happen: kill, notices: 1 },
        Case { case: "the death sub-action's health write", happen: |w, c| rule(w, None, |f| crate::game::effects::death::drop_dying_health(&mut f.game, c)).0, notices: 1 },
        Case { case: "two simulated deaths applied", happen: two_simulated_deaths, notices: 1 },
        Case { case: "a spawn playing dead: the apply's and its own", happen: playing_dead, notices: 2 },
        Case { case: "a death under a held simulated death", happen: |w, c| { simulating(w, c, 950); kill(w, c); }, notices: 0 },
        Case { case: "a revive", happen: |w, c| { kill(w, c); w.forget_told_on::<crate::game::effects::death::DeathNotice>(); revive(w, c); }, notices: 0 },
    ];
    for Case { case, happen, notices } in CASES {
        let (mut w, c, _) = standing_in_a_trigger();
        happen(&mut w, c);
        assert_eq!(
            w.told_on::<crate::game::effects::death::DeathNotice>()
                .iter()
                .filter(|&&x| x == c)
                .count(),
            notices,
            "{case}"
        );
    }
}

fn two_simulated_deaths(w: &mut World, c: u32) {
    for _ in 0..2 {
        apply_by(w, None, c, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0);
    }
}

fn playing_dead(w: &mut World, c: u32) {
    w.script_state_mut(c).unwrap().locals.ints.insert(SPAWN_DEAD.into(), 2);
    spawn_dead(w, c);
}

/// When a creature in an area dies, the creature shall immediately leave its trigger regions, their EXIT queued; one in
/// no area keeps its regions and queues none. [SEffectsHolder_OnDeath 0x006B3620: the area slot 0xA0, JZ at 0x006B3671,
/// RefreshTriggerMembership at 0x006B367D]
#[test]
fn a_dying_creature_leaves_its_trigger_regions() {
    // (case, in an area: so its regions left)
    const CASES: [(&str, bool); 2] = [("in an area", true), ("in no area", false)];
    for (case, in_area) in CASES {
        let (mut w, c, trigger) = standing_in_a_trigger();
        if !in_area {
            w.put_in_area(c, OBJECT_INVALID);
        }
        kill(&mut w, c);
        let regions = w.creature_data(c).regions.clone();
        assert_eq!(regions.is_empty(), in_area, "{case}");
        let exits = if in_area { vec![EXIT] } else { Vec::new() };
        assert_eq!(kinds_for(&mut w, trigger), exits, "{case}");
    }
}

/// When a creature's life changes, the creature shall immediately choose its AI level again: one under its base while
/// dead, its base alive. [OnDeath 0x006B3620 JMP at 0x006B368E, OnRevive 0x006B3690 JMP at 0x006B36CB: slot 0x154,
/// UpdateAILevel 0x006A53E0; 0x007C49B0]
#[test]
fn a_creatures_ai_level_is_chosen_again_at_its_death_and_revival() {
    struct Case {
        case: &'static str,
        happen: fn(&mut World, u32),
        level: i32,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "a death in an area", happen: kill, level: 0 },
        Case { case: "a death in no area, in no list", happen: |w, c| { w.put_in_area(c, OBJECT_INVALID); kill(w, c); }, level: -1 },
        Case { case: "a revive", happen: |w, c| { kill(w, c); revive(w, c); }, level: 1 },
        Case { case: "a revive under a held simulated death runs no hook", happen: |w, c| { kill(w, c); simulating(w, c, 950); revive(w, c); }, level: 0 },
    ];
    for Case { case, happen, level } in CASES {
        let (mut w, c, _) = standing_in_a_trigger();
        assert_eq!(ai_level(&w, c), 1);
        happen(&mut w, c);
        assert_eq!(ai_level(&w, c), level, "{case}");
    }
}

/// When a creature revives, the creature shall immediately hand the host one look-at enable for it; a death hands none.
/// [SEffectsHolder_OnRevive 0x006B3690: LookAt::Enable 0x006CAB00 at 0x006B369D; OnHealthChanged's tail 0x006BC655]
#[test]
fn a_revive_hands_the_host_one_look_at_enable() {
    struct Case {
        case: &'static str,
        happen: fn(&mut World, u32),
        enables: usize,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "a death", happen: kill, enables: 0 },
        Case { case: "a revive", happen: |w, c| { kill(w, c); revive(w, c); }, enables: 1 },
        Case { case: "two deaths and revives", happen: |w, c| { for _ in 0..2 { kill(w, c); revive(w, c); } }, enables: 2 },
        Case { case: "a revive under a held simulated death", happen: |w, c| { kill(w, c); simulating(w, c, 950); revive(w, c); }, enables: 0 },
    ];
    for Case { case, happen, enables } in CASES {
        let (mut w, c, _) = standing_in_a_trigger();
        w.clear_look_at_writes();
        happen(&mut w, c);
        assert_eq!(
            crate::test_support::switches_written(&w),
            vec![(c, true); enables],
            "{case}"
        );
    }
}

/// When a simulated death (1045) ends, the effects manager shall immediately revive its creature only when no death
/// effect is on top and no other simulated death is listed. [RemoveEffect 0x007A08E0: 0x007A0992, 0x007A099F, the
/// holder's slot 0x7C at 0x007A09B0, SEffectsHolder_OnRevive 0x006B3690]
#[test]
fn ending_a_simulated_death_revives_only_its_last_with_no_death_on_top() {
    let (mut w, c) = holder("");
    apply_kind(&mut w, None, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, None, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0);
    w.clear_look_at_writes();
    w.activity_mut(c).unwrap().ai_level.level = 7;
    let handles = get_effects(&mut w, c);
    assert_eq!(handles.len(), 2);
    remove_handle(&mut w, c, handles[0].clone());
    assert!(
        crate::test_support::switches_written(&w).is_empty(),
        "another simulated death is listed"
    );
    assert_eq!(w.activity(c).unwrap().ai_level.level, 7, "no AI level chosen");
    remove_handle(&mut w, c, handles[1].clone());
    assert_eq!(
        crate::test_support::switches_written(&w),
        [(c, true)],
        "the last one's end revives"
    );
    assert_ne!(w.activity(c).unwrap().ai_level.level, 7, "the AI level chosen again");

    let (mut w, c) = holder("");
    apply_kind(&mut w, None, c, TYPE_SIMULATE_DEATH, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
    w.clear_look_at_writes();
    remove_kind(&mut w, c, TYPE_SIMULATE_DEATH);
    assert_eq!(listed(&w, c)[0], (TYPE_SIMULATE_DEATH, true), "ended");
    assert!(
        crate::test_support::switches_written(&w).is_empty(),
        "a death effect is on top: no revival"
    );

    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    simulating(&mut w, p, 953);
    rule(&mut w, None, |f| {
        crate::game::effects::life::remove_effect(&mut f.game, p, 953)
    });
    assert!(
        crate::test_support::switches_written(&w).is_empty(),
        "the hook is a creature's: a placeable revives nothing"
    );
}

/// When a dead creature's health rises above 0, the creature shall immediately remove its innate interactive-marker
/// effects (type 2, duration type 5), and no other. [OnHealthChanged 0x006BC4B0: RemoveInnateType2Effects 0x0069B830 at
/// 0x006BC638]
#[test]
fn a_revive_removes_the_innate_interactive_markers() {
    struct Case {
        case: &'static str,
        simulate: bool,
        ids: &'static [i32],
    }
    #[rustfmt::skip]
    const CASES: [Case; 2] = [
        Case { case: "a revive", simulate: false, ids: &[2, 3] },
        Case { case: "under a held simulated death too", simulate: true, ids: &[2, 3, 4] },
    ];
    for Case { case, simulate, ids } in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        *w.effects_mut(c).unwrap() = vec![
            held(2, DURATION_INNATE, 0, c, 1),
            held(2, DURATION_TEMPORARY, 0, c, 2),
            held(TYPE_VISUAL_EFFECT, DURATION_INNATE, 0, c, 3),
        ]
        .into();
        if simulate {
            simulating(&mut w, c, 4);
        }
        w.set_dead_for_test(c, true);
        rule(&mut w, None, |f| {
            crate::world::creature::life::set_property(
                &mut f.game,
                c,
                crate::game::combat::HEALTH,
                crate::game::combat::CURRENT,
                1.0,
            )
        });
        let valid: Vec<_> = effect_on(&w, c).iter().map(|e| e.id).collect();
        assert_eq!(valid, ids, "{case}");
    }
}

/// When a script removes effects from a creature, the effects manager shall never end its death effect: only its health
/// rising does. [RemoveMatchingEffects 0x007A0C90 spares duration type 6; RemoveDeathEffects 0x007A0D30, the holder's
/// slot 21, from OnHealthChanged 0x006BC4B0]
#[test]
fn a_death_effect_goes_only_by_the_creatures_health_rising() {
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

/// When a creature's health rises above 0 under its death effect, the effects manager shall immediately run
/// REMOVE_EFFECT (34) on its script with the death effect, invalid in it. [RemoveDeathEffectHandler 0x007A1410,
/// RaiseRemoveEffect at 0x007A1442; EndEffect 0x007A0A90 marks it first]
#[test]
fn a_deaths_removal_runs_remove_effect_with_the_death_invalid() {
    let (mut w, c) = holder("keeper");
    write_health(&mut w, c, 20.0);
    write_health(&mut w, c, 0.0);
    let id = the_death(&w, c).id.to_string();
    let log = write_health(&mut w, c, 20.0);
    // The event's type, the effect's type, its integer 0, its id; GetHasEffects passes over it, the only effect.
    assert_eq!(log.len(), 5, "{log:?}");
    assert_eq!(log[..2], [REMOVE_EFFECT_EVENT, "7"]);
    assert_eq!(log[3..], [id.as_str(), "0"]);
}

/// When a death effect stands on its holder, the effects manager shall immediately have the host stop the visual of
/// each valid innate (5) visual effect (type 4), every effect kept listed and valid. [ApplyDeathEffectHandler
/// 0x007A12E0: the matchers 0x007A137D-0x007A13D2 ANDed 0x00A64770, callback 0x007A0C50 answering 3; RemoveVisualEffect
/// 0x007A0150]
#[test]
fn a_standing_death_stops_the_innate_visuals() {
    struct Case {
        case: &'static str,
        before: fn(u32) -> EffectData,
        stops: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 5] = [
        Case { case: "a valid innate visual", before: |c| made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1), stops: true },
        Case { case: "an invalid innate visual", before: |c| invalid(made_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1)), stops: false },
        Case { case: "a temporary visual", before: |c| made_visual(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, c, 1), stops: false },
        Case { case: "a permanent visual", before: |c| made_visual(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, c, 1), stops: false },
        Case { case: "an innate effect of another type", before: |c| made_visual(1014, DURATION_INNATE, c, 1), stops: false },
    ];
    for Case { case, before, stops } in CASES {
        let mut w = World::default();
        let c = drawn(&mut w, "keeper");
        let e = before(c);
        let kept = (e.id, e.invalid);
        *w.effects_mut(c).unwrap() = vec![e].into();
        give_death(&mut w, c, vec![3, 1]);
        let faded: &[(u32, i32, bool)] = if stops { &[(c, 1, false)] } else { &[] };
        assert_eq!(w.visuals().stops(), faded, "{case}: stopped with its fade");
        let first = &list_of(&w, c)[0];
        assert_eq!((first.id, first.invalid), kept, "{case}: kept listed as it was");
    }
    // The creature's own death, its health reaching 0: the innate visual stopped with its fade, the lasting one shown.
    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    apply_visual(&mut w, c, VISUAL, DURATION_PERMANENT);
    let ids: Vec<i32> = list_of(&w, c).with_invalid().iter().map(|e| e.id).collect();
    let [innate, permanent] = ids[..] else {
        panic!("{ids:?}")
    };
    write_health(&mut w, c, 0.0);
    assert_eq!(w.visuals().stops(), [(c, innate, false)], "the innate one's, faded");
    let kept: Vec<(i32, bool, bool)> = list_of(&w, c)
        .with_invalid()
        .iter()
        .filter(|e| e.kind == TYPE_VISUAL_EFFECT)
        .map(|e| (e.id, e.invalid, e.visual.is_made()))
        .collect();
    assert_eq!(
        kept,
        [(innate, false, false), (permanent, false, true)],
        "both kept, the lasting one shown"
    );
}

/// When a death effect is removed, the effects manager shall immediately make again the visual of each valid innate (5)
/// visual effect (type 4), and of no other effect. [RemoveDeathEffectHandler 0x007A1410: the matchers
/// 0x007A1460-0x007A14BC, the apply 0x007A0E30 as callback at 0x007A14C1; ApplyVisualEffect 0x007A00A0]
#[test]
fn a_deaths_removal_makes_the_innate_visuals_again() {
    const DEATH_ID: i32 = 4;
    struct Case {
        case: &'static str,
        beside: fn(u32) -> EffectData,
        made: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 4] = [
        Case { case: "a valid innate visual", beside: |c| unmade_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1), made: true },
        Case { case: "an invalid innate visual", beside: |c| invalid(unmade_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1)), made: false },
        Case { case: "a temporary visual", beside: |c| unmade_visual(TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, c, 1), made: false },
        Case { case: "an innate interactive marker", beside: |c| unmade_visual(2, DURATION_INNATE, c, 1), made: false },
    ];
    // (removal, how the death is removed)
    const REMOVALS: [(&str, fn(&mut World, u32)); 2] = [
        ("its removal", |w, c| {
            rule(w, None, |f| {
                crate::game::effects::life::remove_effect(&mut f.game, c, DEATH_ID)
            })
            .0
        }),
        ("a quiet removal", |w, c| {
            rule(w, None, |f| {
                crate::game::effects::suspend::remove_all_effects_and_drop_quiet(&mut f.game, c)
            })
            .0
        }),
    ];
    for (removal, remove) in REMOVALS {
        for Case { case, beside, made } in CASES {
            let mut w = World::default();
            w.interface_mut().loot_shimmer = true;
            let c = drawn(&mut w, "");
            let death = held(TYPE_DEATH, DURATION_DEATH, 0, c, DEATH_ID);
            // The death first: a quiet removal walks the list in order, so the effect beside it is still valid.
            *w.effects_mut(c).unwrap() = vec![death, beside(c)].into();
            remove(&mut w, c);
            let expected = if made { vec![(c, 1, CRUST)] } else { Vec::new() };
            assert_eq!(w.visuals().shown(), expected, "{removal}, {case}");
        }
    }
}

/// If a death is removed with the holder's events off (a quiet removal), then the effects manager shall never run
/// REMOVE_EFFECT or APPLY_EFFECT for it or for the visuals it makes again. [RaiseRemoveEffect tests +4 at 0x007A0852;
/// RemoveAllEffectsAndDropQuiet 0x007A16F0; ApplyEffect 0x007A0E30 reads +4]
#[test]
fn a_quiet_removal_of_a_death_runs_no_event() {
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let crust = unmade_visual(TYPE_VISUAL_EFFECT, DURATION_INNATE, c, 1);
    *w.effects_mut(c).unwrap() = vec![held(TYPE_DEATH, DURATION_DEATH, 0, c, 4), crust].into();
    let log = rule(&mut w, None, |f| {
        crate::game::effects::suspend::remove_all_effects_and_drop_quiet(&mut f.game, c)
    })
    .1;
    assert!(log.is_empty(), "no event: {log:?}");
    assert!(effect_on(&w, c).is_empty(), "dropped");
}

/// When a script asks HasDeathEffect of a creature, the effects holder shall immediately answer 1 only when its top
/// effect is a valid death-duration one and, with an int above 0, its flag 3 is 1. [HasDeathEffect 0x00668A20:
/// 0x00668B85-0x00668B90; HasTopDeathEffect 0x0079F4A0: 0x0079F4B4, 0x0079F4BA, 0x0079F4C0, 0x0079F4D5]
#[test]
fn has_death_effect_answers_for_a_valid_death_on_top() {
    struct Case {
        case: &'static str,
        effects: fn() -> Vec<EffectData>,
        flag: i32,
        answer: i32,
    }
    #[rustfmt::skip]
    const CASES: [Case; 17] = [
        Case { case: "no effect", effects: Vec::new, flag: 0, answer: 0 },
        Case { case: "no effect with an animation priority", effects: || vec![visual_of_priority_0()], flag: 0, answer: 0 },
        Case { case: "a death of another duration", effects: || vec![death_of_duration(DURATION_TEMPORARY)], flag: 0, answer: 0 },
        Case { case: "a death of another duration, the flag asked", effects: || vec![death_of_duration(DURATION_TEMPORARY)], flag: 1, answer: 0 },
        Case { case: "an invalid death on top", effects: || vec![death_of(true, Some(1))], flag: 0, answer: 0 },
        Case { case: "an invalid top over a valid death", effects: || vec![death_of(false, Some(1)), death_of(true, Some(1))], flag: 0, answer: 0 },
        Case { case: "an invalid top over a valid death, the flag asked", effects: || vec![death_of(false, Some(1)), death_of(true, Some(1))], flag: 1, answer: 0 },
        Case { case: "a valid death, no flag", effects: || vec![death_of(false, None)], flag: 0, answer: 1 },
        Case { case: "a valid death, flag 3 of 2, not asked", effects: || vec![death_of(false, Some(2))], flag: 0, answer: 1 },
        Case { case: "a valid death, flag 3 of 1, asked", effects: || vec![death_of(false, Some(1))], flag: 1, answer: 1 },
        Case { case: "a valid death, flag 3 of 0, asked", effects: || vec![death_of(false, Some(0))], flag: 1, answer: 0 },
        Case { case: "a valid death, flag 3 of 2, asked", effects: || vec![death_of(false, Some(2))], flag: 1, answer: 0 },
        Case { case: "a valid death, no flags, asked", effects: || vec![death_of(false, None)], flag: 1, answer: 0 },
        Case { case: "a valid death, its flags too short, asked", effects: || vec![short_flags()], flag: 1, answer: 0 },
        Case { case: "the later of equal deaths decides", effects: || vec![death_of(true, None), death_of(false, Some(1))], flag: 1, answer: 1 },
        Case { case: "the later of equal deaths, its flag 0, decides", effects: || vec![death_of(false, Some(1)), death_of(false, Some(0))], flag: 1, answer: 0 },
        Case { case: "an effect of higher priority hides the death", effects: || vec![death_of(false, Some(1)), paralysis_1000()], flag: 0, answer: 0 },
    ];
    for Case {
        case,
        effects,
        flag,
        answer,
    } in CASES
    {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        *w.effects_mut(c).unwrap() = effects().into();
        assert_eq!(has_death_effect(&mut w, c, flag), answer, "{case}");
    }
}

/// A death-duration effect of type 7, its validity and its flag 3 as given.
fn death_of(invalid: bool, flag3: Option<i32>) -> EffectData {
    let mut e = EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        invalid,
        ..EffectData::default()
    };
    if let Some(v) = flag3 {
        e.engine.set(crate::game::effects::death::DEATH_RAISED_MARK, v);
    }
    e
}

fn death_of_duration(duration_type: i32) -> EffectData {
    let mut e = death_of(false, Some(1));
    e.duration_type = duration_type;
    e.priority = DEATH_PRIORITY;
    e
}

fn short_flags() -> EffectData {
    let mut e = death_of(false, None);
    e.engine
        .set_flags(vec![1; crate::game::effects::death::DEATH_RAISED_MARK.index()]);
    e
}

fn visual_of_priority_0() -> EffectData {
    EffectData {
        kind: TYPE_VISUAL_EFFECT,
        duration_type: DURATION_TEMPORARY,
        ..EffectData::default()
    }
}

fn paralysis_1000() -> EffectData {
    EffectData {
        kind: TYPE_PARALYZE,
        duration_type: DURATION_TEMPORARY,
        priority: 1000,
        ..EffectData::default()
    }
}

/// When CREATURE_SPAWN_DEAD is read as 1, the creature shall immediately have its health written 0 and die by its own
/// death effect. [ApplySpawnDead 0x006BF710: SetCurrentHealth(0, 1) 0x006BF822-0x006BF827; OnHealthChanged 0x006BC4B0;
/// ApplyDeathEffect 0x007A1A40]
#[test]
fn a_spawn_placed_dead_dies_by_its_own_death() {
    let (mut w, c) = spawned(1);
    assert!(spawn_dead(&mut w, c));
    assert!(w.creature_dead(c));
    let dying: Vec<_> = w.deaths().dying.iter().map(|d| (d.creature, d.killer)).collect();
    assert_eq!(dying, [(c, c)], "dying, its own killer");
}

/// When CREATURE_SPAWN_DEAD is read as 2, the creature shall immediately hold one permanent SimulateDeath of its own
/// marked as the spawn's, its health untouched, unless it holds one so marked. [ApplySpawnDead 0x006BF710:
/// HasSimulateDeath(1) 0x006BF7A6, EngineFlagIs(4) 0x0079F2E0, 0x006BF7EF-0x006BF80A]
#[test]
fn a_spawn_playing_dead_holds_one_marked_simulated_death() {
    struct Case {
        case: &'static str,
        marks: Option<&'static [i32]>,
        after: usize,
    }
    #[rustfmt::skip]
    const CASES: [Case; 6] = [
        Case { case: "none held", marks: None, after: 1 },
        Case { case: "one marked held", marks: Some(&[0, 0, 0, 0, 1]), after: 1 },
        Case { case: "one with the flag 0", marks: Some(&[0, 0, 0, 0, 0]), after: 2 },
        Case { case: "one with the flag 2", marks: Some(&[0, 0, 0, 0, 2]), after: 2 },
        Case { case: "one with the flag -1", marks: Some(&[0, 0, 0, 0, -1]), after: 2 },
        Case { case: "one whose flags end before it", marks: Some(&[1, 1, 1, 1]), after: 2 },
    ];
    for Case { case, marks, after } in CASES {
        let (mut w, c) = spawned(2);
        if let Some(marks) = marks {
            simulating(&mut w, c, 700);
            w.effects_mut(c).unwrap()[0].engine.set_flags(marks.to_vec());
        }
        assert!(spawn_dead(&mut w, c), "{case}");
        let held = simulated(&w, c);
        assert_eq!(held.len(), after, "{case}");
        let added = held.last().unwrap();
        assert_eq!(added.engine.get(SPAWNED_DEAD_MARK), 1, "{case}: the spawn's mark");
        assert_eq!((added.duration_type, added.creator), (DURATION_PERMANENT, c), "{case}");
        assert!(!w.creature_dead(c), "{case}: health untouched");
    }
    let (mut w, c) = spawned(2);
    spawn_dead(&mut w, c);
    spawn_dead(&mut w, c);
    assert_eq!(simulated(&w, c).len(), 1, "a second read adds none");
}

/// When CREATURE_SPAWN_DEAD is read as -1, the creature shall immediately end its death effects and every
/// SimulateDeath, equipped and innate ones too; effects of other types stay. [ApplySpawnDead 0x006BF710:
/// RemoveDeathEffects 0x007A0D30 at 0x006BF83A, RemoveMatchingEffects(TypeIs 0x415, 1) 0x006BF83C-0x006BF85D]
#[test]
fn a_spawn_read_as_minus_1_ends_its_deaths_and_simulated_deaths() {
    let (mut w, c) = spawned(-1);
    struct Listed {
        id: i32,
        kind: i32,
        duration_type: i32,
    }
    #[rustfmt::skip]
    let effects: [Listed; 5] = [
        Listed { id: 900, kind: 1, duration_type: DURATION_DEATH },
        Listed { id: 901, kind: TYPE_SIMULATE_DEATH, duration_type: DURATION_EQUIPPED },
        Listed { id: 902, kind: TYPE_SIMULATE_DEATH, duration_type: DURATION_INNATE },
        Listed { id: 903, kind: TYPE_SIMULATE_DEATH, duration_type: DURATION_PERMANENT },
        Listed { id: 904, kind: 1, duration_type: DURATION_INNATE },
    ];
    for Listed {
        id,
        kind,
        duration_type,
    } in effects
    {
        w.effects_mut(c).unwrap().push(held(kind, duration_type, 0, c, id));
    }
    assert!(spawn_dead(&mut w, c));
    let valid: Vec<_> = effect_on(&w, c).iter().map(|e| e.id).collect();
    assert_eq!(valid, [904]);
}

/// If CREATURE_SPAWN_DEAD is read as neither 1, 2 nor -1, then the creature shall immediately change neither its
/// health, its effects nor its hooks. [ApplySpawnDead 0x006BF710: JNZ at 0x006BF799 to the end]
#[test]
fn a_spawn_read_as_another_value_changes_nothing() {
    for value in [0, 3] {
        let (mut w, c) = spawned(value);
        simulating(&mut w, c, 905);
        spawn_dead(&mut w, c);
        assert!(!w.creature_dead(c), "{value}");
        assert_eq!(effect_on(&w, c).len(), 1, "{value}");
        assert!(
            w.told_on::<crate::game::effects::death::DeathNotice>().is_empty(),
            "{value}"
        );
    }
}

/// When CREATURE_SPAWN_DEAD is read, the creature shall immediately answer whether it is set (not 0), acted on or not;
/// anything but a creature answers 0 and changes nothing. [ApplySpawnDead 0x006BF710: SETNZ at 0x006BF887; it is a
/// CCCreature method]
#[test]
fn a_spawn_dead_read_answers_whether_the_variable_is_set() {
    struct Case {
        case: &'static str,
        value: i32,
        answer: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 5] = [
        Case { case: "0", value: 0, answer: false },
        Case { case: "1", value: 1, answer: true },
        Case { case: "2", value: 2, answer: true },
        Case { case: "-1", value: -1, answer: true },
        Case { case: "a value acted on by none", value: 3, answer: true },
    ];
    for Case { case, value, answer } in CASES {
        let (mut w, c) = spawned(value);
        assert_eq!(spawn_dead(&mut w, c), answer, "{case}");
    }
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.script_state_mut(p).unwrap().locals.ints.insert(SPAWN_DEAD.into(), 2);
    assert!(!spawn_dead(&mut w, p), "a placeable");
    assert!(list_of(&w, p).is_empty() && w.told_on::<crate::game::effects::death::DeathNotice>().is_empty());
}

/// When an inactive creature reads CREATURE_SPAWN_DEAD as 2, the creature shall immediately enter the trigger regions
/// of its place, their ENTER queued, as an active one does, and stay inactive. [ApplySpawnDead 0x006BF710: +0x2C5 set
/// and +0x421 cleared at 0x006BF759; the death hook's RefreshTriggerMembership at 0x006B367D]
#[test]
fn an_inactive_creature_made_to_play_dead_enters_its_trigger_regions() {
    let (mut w, c, trigger) = in_a_trigger(false);
    assert!(w.creature_data(c).regions.is_empty(), "inactive: in no region");
    w.script_state_mut(c).unwrap().locals.ints.insert(SPAWN_DEAD.into(), 2);
    spawn_dead(&mut w, c);
    assert_eq!(w.creature_data(c).regions, [trigger]);
    assert_eq!(kinds_for(&mut w, trigger), [ENTER]);
    assert!(!active_of(&w, c));
}

/// When CREATURE_SPAWN_DEAD is read, the creature shall immediately put back its active and deactivating bytes as they
/// were before the read. [ApplySpawnDead 0x006BF710: 0x006BF759, 0x006BF877, 0x006BF881]
#[test]
fn a_spawn_dead_read_puts_the_active_bytes_back() {
    struct Case {
        case: &'static str,
        active: bool,
        deactivating: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 3] = [
        Case { case: "inactive, deactivating", active: false, deactivating: true },
        Case { case: "active, deactivating", active: true, deactivating: true },
        Case { case: "inactive", active: false, deactivating: false },
    ];
    for value in [0, 1, 2, -1] {
        for Case {
            case,
            active,
            deactivating,
        } in CASES
        {
            let (mut w, c) = spawned(value);
            let o = w.activity_mut(c).unwrap();
            (o.active, o.deactivating) = (active, deactivating);
            spawn_dead(&mut w, c);
            let o = w.activity(c).unwrap();
            assert_eq!(
                (o.active, o.deactivating),
                (active, deactivating),
                "{case}, value {value}"
            );
        }
    }
}

/// When the host plays a decapitation's blood event on a creature that can bleed, the creature shall immediately place
/// visual row 0x402 on itself, once, making no effect. [OnAnimEventDecapitateVFX 0x006A5C10: CanBleed 0x006A3A30 at
/// 0x006A5C3E, 0x006A5C59-0x006A5C80; CanBleed answers 1 for no row, 0x006A3A55]
#[test]
fn a_decapitation_places_the_blood_on_a_creature_that_bleeds() {
    struct Case {
        case: &'static str,
        appearance: i32,
        placed: bool,
    }
    #[rustfmt::skip]
    const CASES: [Case; 3] = [
        Case { case: "one that bleeds", appearance: 2, placed: true },
        Case { case: "one that cannot bleed", appearance: 1, placed: false },
        Case { case: "an appearance with no row bleeds", appearance: 9, placed: true },
    ];
    for Case {
        case,
        appearance,
        placed,
    } in CASES
    {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.model_state_mut(c).unwrap().appearance = appearance;
        rule(&mut w, Some(&BLEEDING), |f| {
            crate::game::effects::engine_adds::on_anim_event_decapitate_vfx(f.game.world, f.game.tables, c)
        });
        let places = if placed {
            vec![VfxPlace {
                object: c,
                row: DECAPITATE_BLOOD_VFX,
            }]
        } else {
            Vec::new()
        };
        assert_eq!(w.visuals().places(), places, "{case}");
        assert!(
            w.visuals().played_once().is_empty() && effect_on(&w, c).is_empty(),
            "{case}: no effect"
        );
    }
}

/// When a clip's weapon-blocked event comes to a creature whose model is drawn at level of detail 2 or nearer, the
/// creature shall immediately place visual row 8 on itself, once; a creature drawn farther shall place nothing, and one
/// with no model (level -1) places it. [OnAnimEventWeaponBlocked 0x006A5B70: IsModelLevelAtMost2 0x007C4990 `CMP EAX, 2;
/// SETLE`, the row at 0x006A5BBC]
#[test]
fn a_blocked_weapon_sparks_on_a_creature_drawn_near() {
    for (level, placed) in [(Some(0), true), (Some(2), true), (Some(3), false), (None, true)] {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        if let Some(level) = level {
            w.insert_model_level(c, level);
        }
        crate::game::effects::engine_adds::on_anim_event_weapon_blocked(&mut w, c);
        let places = if placed {
            vec![VfxPlace {
                object: c,
                row: WEAPON_BLOCKED_VFX,
            }]
        } else {
            Vec::new()
        };
        assert_eq!(w.visuals().places(), places, "level {level:?}");
    }
}

/// When the host plays a deathblow's blood event on a creature that can bleed, the creature shall immediately apply
/// itself an instant visual effect of its own, its row the text's number or 0x3F7. [OnAnimEventDeathblowDamage
/// 0x006A62F0: 0x006A632E, 0x006A6336, 0x006A635D, 0x006A638C-0x006A63D5; ForScript_StringToInt 0x004C0950]
#[test]
fn a_deathblows_blood_is_an_instant_visual_of_the_creatures_own() {
    struct Case {
        case: &'static str,
        appearance: i32,
        text: &'static str,
        row: Option<i32>,
    }
    #[rustfmt::skip]
    const CASES: [Case; 8] = [
        Case { case: "an empty text", appearance: 2, text: "", row: Some(DEATHBLOW_BLOOD_EFFECT) },
        Case { case: "words", appearance: 2, text: "blood", row: Some(DEATHBLOW_BLOOD_EFFECT) },
        Case { case: "a 0", appearance: 2, text: "0", row: Some(DEATHBLOW_BLOOD_EFFECT) },
        Case { case: "a number", appearance: 2, text: "12", row: Some(12) },
        Case { case: "a hex number", appearance: 2, text: "0x10", row: Some(16) },
        Case { case: "an appearance with no row bleeds", appearance: 9, text: "", row: Some(DEATHBLOW_BLOOD_EFFECT) },
        Case { case: "one that cannot bleed", appearance: 1, text: "", row: None },
        Case { case: "one that cannot bleed, a number", appearance: 1, text: "12", row: None },
    ];
    for Case {
        case,
        appearance,
        text,
        row,
    } in CASES
    {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
        w.model_state_mut(c).unwrap().appearance = appearance;
        rule(&mut w, Some(&BLEEDING), |f| {
            crate::game::effects::engine_adds::on_anim_event_deathblow_damage(&mut f.game, c, text)
        });
        let played: Vec<_> = w
            .visuals()
            .played_once()
            .iter()
            .map(|(o, e)| (*o, e.script.ints()[0]))
            .collect();
        assert_eq!(played, row.map(|r| (c, r)).into_iter().collect::<Vec<_>>(), "{case}");
        assert!(effect_on(&w, other).is_empty(), "{case}: on no other");
        if row.is_none() {
            assert!(effect_on(&w, c).is_empty(), "{case}: nothing listed");
            continue;
        }
        let (_, e) = &w.visuals().played_once()[0];
        let shape = (e.kind, e.duration_type, e.duration_ms, e.creator);
        assert_eq!(shape, (TYPE_VISUAL_EFFECT, DURATION_INSTANT, 0, c), "{case}");
        let listed: Vec<_> = effect_on(&w, c).iter().map(|e| (e.kind, e.creator)).collect();
        assert_eq!(listed, [(TYPE_VISUAL_EFFECT, c)], "{case}: listed on itself");
    }
}
