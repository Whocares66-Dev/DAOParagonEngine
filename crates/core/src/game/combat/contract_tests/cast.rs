//! The combat page's requirements: a cast as far as the records go (the cast record behind `CCCreature` +0xB54): what
//! `SetAbilityResult` and an effect shown write into it, and the events the scripts hear from it: ABILITY_CAST_IMPACT
//! at the clip's impact events, at a use with no cast clip and at a projectile's arrival, PROJECTILE_LAUNCHED at the
//! fire.

use super::*;
use crate::game::combat::CastRecord;
use crate::game::combat::ability::{
    ABILITY_CAST_IMPACT, ABILITY_CORE, Flight, ITEM_TYPE, PROJECTILE_LAUNCHED, animation_impact, cast_impact,
    effect_shown, launch_record, projectile_launched, queue_ability_cast_impact, reset_cast_record,
};
use crate::game::combat::projectile::Flying;
use crate::game::commands::{CommandData, Location, USE_ABILITY};
use crate::scripting::commands::names::{GET_CURRENT_EVENT, SET_ABILITY_RESULT, SET_LOCAL_EVENT};
use crate::scripting::events::{EventData, Queued, Scripts};
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::game::Data;
use std::collections::HashMap;
use std::sync::Arc;

/// Fixture: the ability a use carries (Arcane Bolt's id).
const ARCANE_BOLT: i32 = 200254;

/// Scripts by name.
struct Table(HashMap<String, Arc<Script>>);

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// `ability_core` keeping the event it runs on (SetLocalEvent(OBJECT_SELF, "e", GetCurrentEvent())).
fn keeper() -> Table {
    let keeper = Arc::new(Script::assemble(
        ABILITY_CORE,
        vec![
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Const(Value::String("e".into())),
            Op::SelfObject,
            Op::Action {
                command: SET_LOCAL_EVENT,
                args: 3,
            },
            Op::Retn,
        ],
    ));
    Table(HashMap::from([(ABILITY_CORE.to_owned(), keeper)]))
}

/// The event `o`'s `ability_core` last kept, taken.
fn kept(w: &mut World, o: u32) -> Option<EventData> {
    w.get_mut(o).unwrap().locals.events.remove("e")
}

/// A caster using Arcane Bolt on a target 10 m away, the use under way: the world, the caster and the target.
fn using() -> (World, u32, u32) {
    let mut w = World::default();
    let caster = in_area(&mut w, Vec3::ZERO);
    let target = beside(&mut w, caster, Vec3::new(10.0, 0.0, 0.0));
    w.add_command(caster, use_of(ARCANE_BOLT, target, None, Vec3::ZERO));
    w.start_next(caster, &crate::game::NoTables);
    (w, caster, target)
}

/// A use-ability command as CommandUseAbility files it: int 0 the ability, object 0 the target, object 1 the item,
/// vector 0 the point.
fn use_of(ability: i32, target: u32, item: Option<u32>, point: Vec3) -> CommandData {
    CommandData {
        kind: USE_ABILITY,
        ints: vec![ability],
        objects: std::iter::once(target).chain(item).collect(),
        location: Some(Location {
            area: OBJECT_INVALID,
            position: point,
            facing: 0.0,
            orientation: None,
        }),
        ..CommandData::default()
    }
}

/// A record whose every field differs from the reset.
fn filled(target: u32) -> CastRecord {
    CastRecord {
        ability: ARCANE_BOLT,
        target,
        resistance: 2,
        hits: 4,
        point: Vec3::new(1.0, 2.0, 3.0),
        item: 5,
        projectile_target: 7,
    }
}

/// abi_base's `AbilityType` of every ability.
fn of_type(ability_type: i32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().int(
        crate::TABLE_ABILITIES,
        "AbilityType",
        crate::test_support::ANY,
        ability_type,
    )
}

/// The caster's record put as `record`, one ability-impact event of `text`: the event queued to the caster.
fn impact(w: &mut World, data: Option<&dyn Data>, caster: u32, record: CastRecord, text: &str) -> Queued {
    crate::test_support::creature_data_mut(w.get_mut(caster).unwrap()).cast = record;
    assert!(
        animation_impact(w, data.unwrap_or(&crate::game::NoTables), caster, text),
        "raised"
    );
    let (to, q) = w.next_due_to().unwrap();
    assert_eq!(to, caster);
    q
}

/// When a script sets the ability result of a creature whose use is under way, the cast record shall immediately take
/// the use's ability, objects and vector, and the result and projectile target given. [ScriptCommand SetAbilityResult
/// 0x0065E050: 0x0065E09D, 0x0065E0F0..0x0065E165; CDataArrays::GetObject 0x00A5A2B0]
#[test]
fn set_ability_result_fills_the_cast_record_from_the_use_under_way() {
    let (mut w, caster, target) = using();
    let hero = w.hero();
    let area = w.get(caster).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let point = Vec3::new(3.0, 4.0, 5.0);
    // (case, the use's item, the record before, the cells, the arguments, the record after, the cells left)
    type Case = (
        &'static str,
        Option<u32>,
        CastRecord,
        Vec<Value>,
        u8,
        CastRecord,
        Vec<Value>,
    );
    let before = CastRecord {
        hits: 5,
        item: 1234,
        ..CastRecord::RESET
    };
    let after = CastRecord {
        ability: ARCANE_BOLT,
        target,
        point,
        hits: 5,
        ..CastRecord::RESET
    };
    // What each row leaves: three arguments, no item, two arguments (no projectile target popped).
    let three = CastRecord {
        resistance: 4,
        projectile_target: 2,
        item,
        ..after
    };
    let no_item = CastRecord {
        resistance: 1,
        item: OBJECT_INVALID,
        ..after
    };
    let two = CastRecord {
        resistance: 4,
        item: OBJECT_INVALID,
        ..after
    };
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        ("three arguments", Some(item), before, vec![O(caster), I(4), I(2)], 3, three, vec![]),
        ("no object 1 writes no item", None, before, vec![O(caster), I(1), I(0)], 3, no_item, vec![]),
        ("two arguments write projectile target 0", None, before, vec![O(caster), I(4), I(99)], 2, two, vec![I(99)]),
    ];
    for (case, use_item, record, cells, args, want, left) in cases {
        let o = w.get_mut(caster).unwrap();
        crate::test_support::creature_data_mut(o).cast = CastRecord {
            projectile_target: 7,
            ..record
        };
        o.current = Some(use_of(ARCANE_BOLT, target, use_item, point));
        let stack = crate::test_support::call_counted(&mut w, hero, SET_ABILITY_RESULT, &cells, args);
        assert_eq!(stack, left, "{case}: nothing pushed");
        assert_eq!(
            crate::test_support::creature_data(w.get(caster).unwrap()).cast,
            want,
            "{case}"
        );
    }
}

/// If the object a script sets the ability result of is no creature or has no use under way, then the cast record shall
/// immediately stay as it was, the script going on. [SetAbilityResult 0x0065E050: GetCreatureById 0x005D58C0 at
/// 0x0065E0D3, GetCurrentCommand 0x0073C5F0 at 0x0065E0EE]
#[test]
fn set_ability_result_writes_nothing_without_a_creatures_use_under_way() {
    let (mut w, caster, _) = using();
    let hero = w.hero();
    let area = w.get(caster).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(p).unwrap().current = Some(use_of(ARCANE_BOLT, p, None, Vec3::new(1.0, 1.0, 1.0)));
    let queued = in_area(&mut w, Vec3::ZERO);
    w.get_mut(queued)
        .unwrap()
        .commands
        .push_back(use_of(ARCANE_BOLT, queued, None, Vec3::new(1.0, 1.0, 1.0)));
    for (case, o) in [
        ("a placeable with a use", p),
        ("a creature with a use only queued", queued),
    ] {
        assert!(
            call(&mut w, hero, SET_ABILITY_RESULT, &[O(o), I(4), I(2)]).is_empty(),
            "{case}"
        );
        assert!(w.creature(o).is_none_or(|c| c.cast == CastRecord::RESET), "{case}");
    }
}

/// When a creature's playing clip raises an ability-impact event, the creature shall immediately queue
/// ABILITY_CAST_IMPACT to itself on ability_core from its record's target, ability, result and counter.
/// [CCCreature::RaiseAbilityImpact 0x006AF430: 0x006AF4DA..0x006AF5C6]
#[test]
fn an_ability_impact_event_queues_cast_impact_from_the_cast_record() {
    use crate::scripting::event_types::ability_cast_impact::{ABILITY, HIT, RESULT, TARGET};
    let (mut w, caster, target) = using();
    w.clock_mut().now = 5.0;
    let q = impact(&mut w, None, caster, filled(target), "");
    assert_eq!(
        (q.at, q.event.kind, q.script.as_deref()),
        (w.world_ms(), ABILITY_CAST_IMPACT, Some(ABILITY_CORE))
    );
    assert_eq!((q.event.creator, q.event.target), (caster, target));
    assert_eq!(q.event.data.objects(), [caster, OBJECT_INVALID, target]);
    assert_eq!(q.event.data.ints(), [ARCANE_BOLT, 2, 4]);
    assert_eq!(q.event.data.get(TARGET), target, "the record's target");
    assert_eq!(
        [ABILITY, RESULT, HIT].map(|slot| q.event.data.get(slot)),
        [ARCANE_BOLT, 2, 4],
        "the record's ability and result, and the counter"
    );
    assert_eq!(q.event.data.vectors().len(), 1);
    assert_eq!(
        q.event.data.get(crate::scripting::event_types::ability_cast_impact::AT),
        Vec3::new(1.0, 2.0, 3.0),
        "the record's vector"
    );
}

/// When an ability-impact event carries a string, the creature shall immediately give ABILITY_CAST_IMPACT int 3 = 0 if
/// the string begins with "Left" and 1 otherwise; with none it shall have no int 3. [RaiseAbilityImpact
/// 0x006AF539..0x006AF55D, wstring::find 0x004C0FB0]
#[test]
fn an_impacts_int_3_says_whether_its_string_does_not_begin_with_left() {
    use crate::scripting::event_types::ability_cast_impact::NOT_LEFT;
    let (mut w, caster, target) = using();
    // (case, the event's string, the ints after the counter)
    let cases: [(&str, &str, &[i32]); 5] = [
        ("no string", "", &[]),
        ("Left", "Left", &[0]),
        ("a string beginning with Left", "LeftHand", &[0]),
        ("another string", "|PlayHit", &[1]),
        ("Left not at the start", "|Left", &[1]),
    ];
    for (case, text, rest) in cases {
        let q = impact(&mut w, None, caster, filled(target), text);
        assert_eq!(&q.event.data.ints()[3..], rest, "{case}");
        if let [not_left] = rest {
            assert_eq!(q.event.data.get(NOT_LEFT), *not_left, "{case}: int 3");
        }
    }
}

/// When an ability-impact event, an arrival or a use with no clip raises ABILITY_CAST_IMPACT, the cast record shall
/// immediately give as its object 1 the item for an ability of type 4 and -1 for any other or no row.
/// [SetItemObjectForAbility 0x006A0DA0 at 0x006AF4F5, 0x007E7253, 0x007A7712]
#[test]
fn a_cast_impacts_object_1_is_the_item_only_for_an_item_ability() {
    let (mut w, caster, target) = using();
    let item = of_type(ITEM_TYPE);
    let spell = of_type(1);
    // (case, the rows, object 1)
    let cases: [(&str, Option<&dyn Data>, u32); 3] = [
        ("an item ability", Some(&item), filled(target).item),
        ("a spell", Some(&spell), OBJECT_INVALID),
        ("no row", None, OBJECT_INVALID),
    ];
    for (case, data, object) in cases {
        assert_eq!(
            impact(&mut w, data, caster, filled(target), "")
                .event
                .data
                .get(crate::scripting::event_types::ability_cast_impact::ITEM),
            object,
            "{case}: a clip's"
        );
        queue_ability_cast_impact(
            &mut w,
            data.unwrap_or(&crate::game::NoTables),
            caster,
            caster,
            &filled(target),
            &Flying::new(Vec3::ZERO),
            None,
        );
        assert_eq!(
            w.next_due_to()
                .unwrap()
                .1
                .event
                .data
                .get(crate::scripting::event_types::ability_cast_impact::ITEM),
            object,
            "{case}: an arrival's"
        );
        crate::test_support::creature_data_mut(w.get_mut(caster).unwrap()).cast = filled(target);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = data;
        cast_impact(&mut f.game, caster);
        assert_eq!(
            w.next_due_to()
                .unwrap()
                .1
                .event
                .data
                .get(crate::scripting::event_types::ability_cast_impact::ITEM),
            object,
            "{case}: a use with no clip's"
        );
    }
}

/// When an ability-impact event is raised, the cast record shall immediately count it, so a clip's impacts carry 1, 2,
/// 3 from a reset record and number on from the counter as it stood. [RaiseAbilityImpact 0x006AF526..0x006AF534;
/// CastRecord::Reset 0x00695420]
#[test]
fn each_ability_impact_counts_on_from_the_record() {
    let (mut w, caster, target) = using();
    let q = impact(&mut w, None, caster, filled(target), "");
    assert_eq!(
        (
            q.event
                .data
                .get(crate::scripting::event_types::ability_cast_impact::HIT),
            crate::test_support::creature_data(w.get(caster).unwrap()).cast.hits
        ),
        (4, 5),
        "from the counter as it stood"
    );
    assert!(animation_impact(&mut w, &crate::game::NoTables, caster, ""));
    assert_eq!(
        w.next_due_to()
            .unwrap()
            .1
            .event
            .data
            .get(crate::scripting::event_types::ability_cast_impact::HIT),
        5
    );
    reset_cast_record(&mut w, caster);
    effect_shown(&mut w, caster, ARCANE_BOLT, target);
    let counted: Vec<i32> = (0..3)
        .map(|_| {
            assert!(animation_impact(&mut w, &crate::game::NoTables, caster, ""));
            w.next_due_to()
                .unwrap()
                .1
                .event
                .data
                .get(crate::scripting::event_types::ability_cast_impact::HIT)
        })
        .collect();
    assert_eq!(counted, [1, 2, 3], "from a reset record");
}

/// If the cast record has no ability, then at an ability-impact event the creature shall immediately raise nothing and
/// leave the counter. [RaiseAbilityImpact 0x006AF488]
#[test]
fn an_ability_impact_of_a_record_with_no_ability_raises_nothing() {
    let (mut w, caster, target) = using();
    for (case, record) in [
        (
            "a filled record of ability 0",
            CastRecord {
                ability: 0,
                ..filled(target)
            },
        ),
        ("the reset", CastRecord::RESET),
    ] {
        crate::test_support::creature_data_mut(w.get_mut(caster).unwrap()).cast = record;
        assert!(
            !animation_impact(&mut w, &crate::game::NoTables, caster, "|PlayHit"),
            "{case}"
        );
        assert!(w.next_due_to().is_none(), "{case}");
        assert_eq!(
            crate::test_support::creature_data(w.get(caster).unwrap()).cast,
            record,
            "{case}"
        );
    }
}

/// While the world is held, the creature shall keep the ABILITY_CAST_IMPACT of an ability impact queued until the hold
/// ends. [RaiseAbilityImpact 0x006AF430: AIMaster::AddEventDeltaTime 0x0064ACE0 at 0x006AF5C6]
#[test]
fn an_ability_impact_is_queued_not_run() {
    let (mut w, caster, target) = using();
    reset_cast_record(&mut w, caster);
    effect_shown(&mut w, caster, ARCANE_BOLT, target);
    while w.next_due_to().is_some() {}
    w.set_held(true);
    assert!(animation_impact(&mut w, &crate::game::NoTables, caster, ""));
    assert!(w.next_due_to().is_none(), "held: the impact waits");
    w.set_held(false);
    assert_eq!(
        w.next_due_to().map(|(to, q)| (to, q.event.kind)),
        Some((caster, ABILITY_CAST_IMPACT))
    );
}

/// When an effect with an animation begins to show on a creature, the cast record shall immediately take the effect's
/// ability and its object 1 as the target, if the effect has an ability. [ExecuteEffect's sub-action 51 0x007AAC10 at
/// 0x007AB171, FillCastRecordFromEffect 0x006A3B90: 0x006A3B95..0x006A3BB5]
#[test]
fn an_effect_shown_fills_the_cast_records_ability_and_target() {
    const OVERWHELM: i32 = 90129;
    let (mut w, caster, target) = using();
    // (case, the record before, the effect's ability, its partner, the record after)
    let filled_shown = CastRecord {
        ability: OVERWHELM,
        target: caster,
        ..filled(target)
    };
    let reset_shown = CastRecord {
        ability: OVERWHELM,
        target,
        ..CastRecord::RESET
    };
    #[rustfmt::skip]
    let cases = [
        ("a filled record takes the ability and target alone", filled(target), OVERWHELM, caster, filled_shown),
        ("the reset takes them", CastRecord::RESET, OVERWHELM, target, reset_shown),
        ("no ability writes nothing", filled(target), 0, caster, filled(target)),
    ];
    for (case, before, ability, partner, after) in cases {
        crate::test_support::creature_data_mut(w.get_mut(caster).unwrap()).cast = before;
        effect_shown(&mut w, caster, ability, partner);
        assert_eq!(
            crate::test_support::creature_data(w.get(caster).unwrap()).cast,
            after,
            "{case}"
        );
    }
    // An effect with one object: the shown top effect's partner is none (GetObject(1) 0x00A5A2D9), written as target.
    w.get_mut(caster)
        .unwrap()
        .effects
        .push(crate::game::effects::EffectData {
            kind: 1043,
            ability: OVERWHELM,
            animation: 10,
            priority: 10,
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                objects: vec![caster],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..crate::game::effects::EffectData::default()
        });
    let (_, _, ability, partner, _) = crate::game::effects::animation::top_effect(&w, caster).unwrap();
    effect_shown(&mut w, caster, ability, partner);
    let record = crate::test_support::creature_data(w.get(caster).unwrap()).cast;
    assert_eq!((record.ability, record.target), (OVERWHELM, OBJECT_INVALID));
}

/// When an effect's clip raises its impact events after the command's end reset the record, the creature shall
/// immediately queue one ABILITY_CAST_IMPACT for each, numbered 1 to N. [FillCastRecordFromEffect 0x006A3B90,
/// RaiseAbilityImpact 0x006AF430; the vanilla log of #262, Overwhelm 90129]
#[test]
fn an_effect_clip_raises_numbered_impacts() {
    use crate::scripting::event_types::ability_cast_impact::HIT;
    const OVERWHELM: i32 = 90129;
    let (mut w, caster, victim) = using();
    reset_cast_record(&mut w, caster);
    effect_shown(&mut w, caster, OVERWHELM, victim);
    // The enter clip's six events: 0.00, 0.60 with no string, 1.43 and 1.90 '|PlayHit', 2.53 and 3.13 none.
    for text in ["", "", "|PlayHit", "|PlayHit", "", ""] {
        assert!(animation_impact(&mut w, &crate::game::NoTables, caster, text));
    }
    let mut seen = Vec::new();
    let mut numbers = Vec::new();
    while let Some((to, q)) = w.next_due_to() {
        assert_eq!(
            (to, q.event.kind, q.event.target),
            (caster, ABILITY_CAST_IMPACT, victim)
        );
        assert_eq!(q.event.data.objects(), [caster, OBJECT_INVALID, victim]);
        seen.push(q.event.data.ints().to_vec());
        numbers.push(q.event.data.get(HIT));
    }
    let unset = CastRecord::RESET.resistance;
    let counted: [&[i32]; 6] = [
        &[OVERWHELM, unset, 1],
        &[OVERWHELM, unset, 2],
        &[OVERWHELM, unset, 3, 1],
        &[OVERWHELM, unset, 4, 1],
        &[OVERWHELM, unset, 5],
        &[OVERWHELM, unset, 6],
    ];
    assert_eq!(seen, counted);
    assert_eq!(numbers, [1, 2, 3, 4, 5, 6], "numbered 1 to N");
    reset_cast_record(&mut w, caster);
    assert!(
        !animation_impact(&mut w, &crate::game::NoTables, caster, ""),
        "the next end's reset: no ability until the next effect"
    );
}

/// After SetAbilityResult during a use, at the cast clip's impact the creature shall immediately queue
/// ABILITY_CAST_IMPACT with the use's target, its vector as location 0, the result given and the count from 1.
/// [SetAbilityResult 0x0065E050, RaiseAbilityImpact 0x006AF430]
#[test]
fn a_cast_clips_impact_is_the_records_from_set_ability_result() {
    use crate::scripting::event_types::ability_cast_impact::{HIT, RESULT, TARGET};
    let (mut w, caster, target) = using();
    reset_cast_record(&mut w, caster);
    {
        let c = w.get_mut(caster).unwrap().current.as_mut().unwrap();
        c.location.as_mut().unwrap().position = Vec3::new(1.0, 2.0, 3.0);
    }
    call(&mut w, caster, SET_ABILITY_RESULT, &[O(caster), I(3), I(0)]);
    assert!(animation_impact(&mut w, &crate::game::NoTables, caster, ""));
    let (_, q) = w.next_due_to().unwrap();
    assert_eq!(q.event.data.ints(), [ARCANE_BOLT, 3, 1]);
    assert_eq!(
        [RESULT, HIT].map(|slot| q.event.data.get(slot)),
        [3, 1],
        "the result given, the count from 1"
    );
    assert_eq!(q.event.data.objects(), [caster, OBJECT_INVALID, target]);
    assert_eq!(q.event.data.get(TARGET), target, "the use's target");
    assert_eq!(
        q.event.data.get(crate::scripting::event_types::ability_cast_impact::AT),
        Vec3::new(1.0, 2.0, 3.0)
    );
}

/// When an ability's projectile is loaded, the cast record shall immediately be the projectile's, whole, and the
/// caster's the reset; a load with no caster hands on the reset. [OnAnimEventProjectileLoad 0x006B6F60:
/// 0x006B729A..0x006B72B3; CastRecord's assignment 0x0069EBF0, Reset 0x00695420]
#[test]
fn a_load_hands_the_whole_cast_record_to_the_projectile() {
    let (mut w, caster, target) = using();
    let area = w.get(caster).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let record = CastRecord { item, ..filled(target) };
    crate::test_support::creature_data_mut(w.get_mut(caster).unwrap()).cast = record;
    assert_eq!(launch_record(&mut w, caster), record, "every field");
    assert_eq!(
        crate::test_support::creature_data(w.get(caster).unwrap()).cast,
        CastRecord::RESET,
        "the caster's reset"
    );
    assert_eq!(
        launch_record(&mut w, caster),
        CastRecord::RESET,
        "a second load hands on the reset"
    );
    assert_eq!(launch_record(&mut w, OBJECT_INVALID), CastRecord::RESET, "no caster");
}

/// When an ability's projectile is fired, the creature shall immediately run PROJECTILE_LAUNCHED (93) on ability_core:
/// creator, target and sole object the caster, int 0 and location 0 the record's. [CCCreature::RaiseProjectileLaunched
/// 0x006AFA40: 0x006AFAE6..0x006AFB4C; DeliverEventScript 0x006985F0]
#[test]
fn the_fire_runs_projectile_launched_from_the_loaded_record() {
    let (mut w, caster, target) = using();
    let mut scripts = keeper();
    let queued = w.queue_len();
    let record = CastRecord {
        ability: ARCANE_BOLT + 1,
        ..filled(target)
    };
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    projectile_launched(&mut f.game, caster, Some(&record));
    assert_eq!(w.queue_len(), queued, "run, not queued");
    let e = kept(&mut w, caster).expect("ability_core ran");
    assert_eq!((e.kind, e.creator, e.target), (PROJECTILE_LAUNCHED, caster, caster));
    assert_eq!(e.data.objects(), [caster]);
    assert_eq!(
        e.data.ints(),
        [ARCANE_BOLT + 1],
        "the loaded record's ability, not the use's"
    );
    assert_eq!(e.data.vectors().len(), 1);
    assert_eq!(
        e.data.get(crate::scripting::event_types::projectile_launched::AT),
        Vec3::new(1.0, 2.0, 3.0)
    );
}

/// When a projectile is fired, the creature shall immediately pop its oldest loaded projectile and clear its look-at's
/// loaded byte, PROJECTILE_LAUNCHED raised only for a record with an ability. [RaiseProjectileLaunched 0x006AFA40:
/// 0x006AFA6F, 0x006AFA8F, 0x006AFAAA; CCObject::RaiseProjectileLaunched 0x006985A0 at 0x006AFB69]
#[test]
fn the_fire_pops_the_oldest_loaded_projectile() {
    // (case, the loaded record, PROJECTILE_LAUNCHED raised)
    let target = 9;
    #[rustfmt::skip]
    let cases = [
        ("a record with an ability", Some(filled(target)), true),
        ("no projectile behind the launch", None, false),
        ("a record of no ability", Some(CastRecord { ability: 0, ..filled(target) }), false),
        ("the reset", Some(CastRecord::RESET), false),
    ];
    for (case, record, raised) in cases {
        let (mut w, caster, _) = using();
        let mut scripts = keeper();
        let o = w.get_mut(caster).unwrap();
        for id in [70, 71, 72] {
            o.loaded.on_anim_event_projectile_load(id);
        }
        o.loaded.load_look_at();
        let queued = w.queue_len();
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.scripts = Some(&mut scripts);
        let popped = projectile_launched(&mut f.game, caster, record.as_ref());
        assert_eq!(popped, Some(70), "{case}");
        let loaded = &w.get(caster).unwrap().loaded;
        assert_eq!(
            (loaded.queue.clone(), loaded.look_loaded),
            (vec![71, 72], false),
            "{case}"
        );
        assert_eq!(kept(&mut w, caster).is_some(), raised, "{case}");
        assert_eq!(w.queue_len(), queued, "{case}: nothing queued");
    }
}

/// A projectile at (4, 5, 6) launched toward `aim` by its first update: its heading set, its place unmoved.
fn launched_toward(aim: Vec3) -> Flying {
    let flight = Flight {
        initial: 10.0,
        acceleration: 0.0,
        min: 10.0,
        top: 10.0,
        simulation: false,
        mass: 0.0,
        static_collisions: false,
        dynamic_collisions: false,
        length: 0.0,
        width: 0.0,
    };
    let mut flying = Flying::new(Vec3::new(4.0, 5.0, 6.0));
    flying.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
    flying
}

/// When an ability's projectile arrives, the projectile shall immediately queue ABILITY_CAST_IMPACT to its receiver on
/// ability_core: object 0 the receiver, ints ability and result, its place and heading.
/// [CProjectile::QueueAbilityCastImpact 0x007E71C0: 0x007E7221..0x007E72B0, 0x007E7313, 0x007E7370]
#[test]
fn an_ability_projectiles_arrival_queues_cast_impact_to_its_receiver() {
    use crate::scripting::event_types::ability_cast_impact::{ABILITY, RESULT};
    let (mut w, caster, target) = using();
    w.clock_mut().now = 5.0;
    let flying = launched_toward(Vec3::new(4.0, 15.0, 6.0));
    for (case, receiver) in [("the caster", caster), ("another", target)] {
        queue_ability_cast_impact(
            &mut w,
            &crate::game::NoTables,
            caster,
            receiver,
            &filled(target),
            &flying,
            None,
        );
        let (to, q) = w.next_due_to().unwrap();
        assert_eq!(
            (to, q.at, q.event.kind, q.script.as_deref()),
            (receiver, w.world_ms(), ABILITY_CAST_IMPACT, Some(ABILITY_CORE)),
            "{case}"
        );
        assert_eq!(q.event.target, OBJECT_INVALID, "{case}: left for the dispatcher");
        assert_eq!(
            q.event
                .data
                .get(crate::scripting::event_types::ability_cast_impact::CASTER),
            receiver,
            "{case}"
        );
        assert_eq!(q.event.data.ints(), [ARCANE_BOLT, 2], "{case}");
        assert_eq!(
            [ABILITY, RESULT].map(|slot| q.event.data.get(slot)),
            [ARCANE_BOLT, 2],
            "{case}: the ability and the result"
        );
        assert_eq!(q.event.data.vectors().len(), 2, "{case}");
        assert_eq!(
            q.event.data.get(crate::scripting::event_types::ability_cast_impact::AT),
            Vec3::new(4.0, 5.0, 6.0),
            "{case}"
        );
        assert_eq!(
            q.event
                .data
                .get(crate::scripting::event_types::ability_cast_impact::HEADING),
            flying.heading(),
            "{case}"
        );
    }
}

/// When an ability's projectile arrives, the projectile shall immediately give as ABILITY_CAST_IMPACT's objects from 2
/// the record's target with no hit list, and the list's ids in order with one. [QueueAbilityCastImpact 0x007E71C0:
/// 0x007E726A, 0x007E72BC..0x007E7313]
#[test]
fn an_arrivals_objects_name_the_hits_or_the_records_target() {
    let (mut w, caster, target) = using();
    let area = w.get(caster).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    let item = of_type(ITEM_TYPE);
    let flying = launched_toward(Vec3::new(14.0, 5.0, 6.0));
    // (case, the receiver, the hit list, the objects)
    #[rustfmt::skip]
    let cases: [(&str, u32, Option<&[u32]>, Vec<u32>); 4] = [
        ("no hit list: the record's target", caster, None, vec![caster, filled(target).item, target]),
        ("a hit list: its ids in order", caster, Some(&[30, 20][..]), vec![caster, filled(target).item, 30, 20]),
        ("an empty hit list: no object 2", caster, Some(&[][..]), vec![caster, filled(target).item]),
        ("a receiver that is no creature: no item", chest, None, vec![chest, OBJECT_INVALID, target]),
    ];
    for (case, receiver, hits, objects) in cases {
        queue_ability_cast_impact(&mut w, &item, caster, receiver, &filled(target), &flying, hits);
        assert_eq!(w.next_due_to().unwrap().1.event.data.objects(), objects, "{case}");
    }
}

/// When a use with no cast clip strikes, the creature shall immediately queue ABILITY_CAST_IMPACT to itself on
/// ability_core: objects itself, -1 and the record's target, ints its ability and result.
/// [CSSubActionHandler::UseAbility 0x007A7440: 0x007A761E, 0x007A76AB..0x007A781A]
#[test]
fn a_use_with_no_cast_clip_queues_cast_impact_from_the_record() {
    use crate::scripting::event_types::ability_cast_impact::{ABILITY, RESULT};
    let (mut w, caster, target) = using();
    let mut scripts = keeper();
    w.clock_mut().now = 2.0;
    crate::test_support::creature_data_mut(w.get_mut(caster).unwrap()).cast = CastRecord {
        ability: ARCANE_BOLT,
        target,
        point: Vec3::new(10.0, 0.0, 0.0),
        ..CastRecord::RESET
    };
    cast_impact(&mut crate::scripting::delivery::functions(&mut w).game, caster);
    let (to, q) = w.next_due_to().unwrap();
    assert_eq!(
        (to, q.at, q.event.kind, q.script.as_deref()),
        (caster, w.world_ms(), ABILITY_CAST_IMPACT, Some(ABILITY_CORE))
    );
    assert_eq!(q.event.target, OBJECT_INVALID, "left for the dispatcher");
    assert_eq!(
        q.event.data.ints(),
        [ARCANE_BOLT, CastRecord::RESET.resistance],
        "the result unset until SetAbilityResult"
    );
    assert_eq!(
        [ABILITY, RESULT].map(|slot| q.event.data.get(slot)),
        [ARCANE_BOLT, CastRecord::RESET.resistance],
        "its ability and result"
    );
    assert_eq!(q.event.data.objects(), [caster, OBJECT_INVALID, target]);
    assert_eq!(
        q.event.data.get(crate::scripting::event_types::ability_cast_impact::AT),
        Vec3::new(10.0, 0.0, 0.0)
    );
    cast_impact(&mut crate::scripting::delivery::functions(&mut w).game, caster);
    let done = crate::scripting::events::dispatch(&mut w, &mut scripts, None);
    assert_eq!(
        done.ran.iter().map(|r| (r.0.as_str(), r.1)).collect::<Vec<_>>(),
        [(ABILITY_CORE, caster)]
    );
    assert_eq!(
        kept(&mut w, caster).map(|e| e.data.ints().to_vec()),
        Some(vec![ARCANE_BOLT, CastRecord::RESET.resistance])
    );
}
