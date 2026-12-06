//! The use-ability command's requirements: its pending step (`UseAbilityPending` 0x007A83F0, COMMAND_PENDING on the
//! caster's script and its answer), the events it runs or queues on ability_core (CAST_START, PROJECTILE_LAUNCHED,
//! CAST_IMPACT) and its completion.

use super::*;
use crate::game::combat::CastRecord;
use crate::game::combat::ability::{
    ABILITY_CAST_START, ABILITY_CORE, NOT_A_CREATURE, PROJECTILE_LAUNCHED, RESULT_SUCCESS, ability_pending,
    cast_impact, cast_start, projectile_launched,
};
use crate::game::combat::attack::FAILED;
use crate::game::commands::{COMMAND_COMPLETE, USE_ABILITY};
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_OBJECT, SET_LOCAL_INT, SET_LOCAL_OBJECT,
};
use crate::scripting::event_types::command_pending;
use crate::scripting::events::EventData;

/// m2da_base's numbers of the tables read (the scripts' `TABLE_*`; DAOLib dev/gda_tables.csv):
/// ranges, spellconjuringspeeds, anim_* (Animations), prj_base (Projectiles).
const TABLE_RANGES: i32 = 134;
const TABLE_CONJURING_SPEEDS: i32 = 135;
const TABLE_ANIMATIONS: i32 = 0;
const TABLE_PROJECTILES: i32 = 1006;

pub(super) const ARCANE_BOLT: i32 = 200254;

/// Arcane Bolt's rows as the install has them.
pub(super) const BOLT_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (abi_base::ID, "AbilityType", ARCANE_BOLT, 2),
        (abi_base::ID, "TargetType", ARCANE_BOLT, 4),
        (abi_base::ID, "Range", ARCANE_BOLT, 4),
        (abi_base::ID, "Speed", ARCANE_BOLT, 1),
        (abi_base::ID, "ConjureAnim", ARCANE_BOLT, 244),
        (abi_base::ID, "CastAnim", ARCANE_BOLT, 246),
        (abi_base::ID, "Projectile", ARCANE_BOLT, 137),
        (abi_base::ID, "Flags", ARCANE_BOLT, 0),
        (TABLE_CONJURING_SPEEDS, "Speed", 1, 0),
        (TABLE_CONJURING_SPEEDS, "Speed", 2, 1),
        (TABLE_ANIMATIONS, "TransitionTo", 244, 264),
    ],
    floats: &[
        (abi_base::ID, "Cost", ARCANE_BOLT, 15.0),
        (TABLE_RANGES, "PrimaryRange", 4, 35.0),
        (TABLE_PROJECTILES, "InitialSpeed", 137, 5.0),
        (TABLE_PROJECTILES, "Acceleration", 137, 10.0),
        (TABLE_PROJECTILES, "MinSpeed", 137, 15.0),
        (TABLE_PROJECTILES, "TopSpeed", 137, 40.0),
    ],
    ..crate::test_support::Tables::NONE
};

/// [`BOLT_ROWS`] as the tables a test hands the game.
pub(super) fn bolt_rows() -> TableRows {
    TableRows::default().with(&BOLT_ROWS)
}

/// The caster's own script, named by its template.
const MAGE_CORE: &str = "mage_core";

/// The current event's ints 0..4 and objects 0..4 stored on OBJECT_SELF as locals "i0".. and "o0.." (GetEventInteger
/// 113 and GetEventObject 117 over GetCurrentEvent 108; SetLocalInt 64, SetLocalObject 73); then `tail`.
pub(super) fn recorder(name: &str, tail: Vec<Op>) -> Arc<Script> {
    let mut ops = Vec::new();
    for i in 0..4 {
        for (read, store, local) in [
            (GET_EVENT_INTEGER, SET_LOCAL_INT, format!("i{i}")),
            (GET_EVENT_OBJECT, SET_LOCAL_OBJECT, format!("o{i}")),
        ] {
            ops.extend([
                Op::Const(I(i)),
                Op::Action {
                    command: GET_CURRENT_EVENT,
                    args: 0,
                },
                Op::Action { command: read, args: 2 },
                Op::Const(Value::String(local.into())),
                Op::SelfObject,
                Op::Action {
                    command: store,
                    args: 3,
                },
            ]);
        }
    }
    ops.extend(tail);
    script(name, ops)
}

/// A caster with Arcane Bolt and 20 mana, its script [`MAGE_CORE`], using the bolt on a target 10 m away: the world,
/// the caster and the target.
pub(super) fn bolt_scene() -> (World, u32, u32) {
    let (mut w, area) = world();
    let caster = creature(&mut w, area);
    let target = crate::test_support::creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
    with_script(&mut w, caster, MAGE_CORE);
    listed(&mut w, caster, AbilityType::Talent, ARCANE_BOLT);
    stored_mana(&mut w, caster, 20.0);
    using(&mut w, caster, ARCANE_BOLT, target);
    (w, caster, target)
}

/// A use's pending step: the bolt's (no item) or a poultice's (its item).
#[derive(Clone, Copy, Debug)]
enum Use {
    Bolt,
    Poultice,
}

/// The pending step of `what` by its caster at its target, the step's vector 0 `at`, the caster's own script keeping
/// the event it is given and answering 1: the answer, the event, the world, the caster, the target and the item.
fn pending_of(what: Use, at: Vec3) -> (Result<(), i32>, Option<EventData>, World, u32, u32, u32) {
    let (mut w, caster, target, item, ability, rows) = match what {
        Use::Bolt => {
            let (w, caster, target) = bolt_scene();
            (w, caster, target, OBJECT_INVALID, ARCANE_BOLT, bolt_rows())
        }
        Use::Poultice => {
            let (w, hero, item) = poultice_scene(3);
            (w, hero, hero, item, POULTICE, TableRows::default().with(&ITEM_ROWS))
        }
    };
    with_script(&mut w, caster, MAGE_CORE);
    let mut scripts = Scripts::default().with(keeper(MAGE_CORE, answer(RESULT_SUCCESS)));
    let answer = rule_in(&mut w, &rows, Some(&mut scripts), |f| {
        ability_pending(&mut f.game, caster, ability, target, item, at)
    });
    let event = local_event(&w, caster, "e");
    (answer, event, w, caster, target, item)
}

/// When a use reaches its pending step, the use-ability command shall immediately run COMMAND_PENDING on the caster's
/// script as the caster: ints 25 and the ability, objects caster, target, item or -1. [UseAbilityPending 0x007A83F0:
/// 0x007A84EE, 0x007A84F6, SetInteger at 0x007A8503 and 0x007A8513, 0x007A852F, 0x007A853F, RunEventScript 0x00698960
/// at 0x007A8563; SetItemObjectForAbility 0x006A0DA0: SetObject(2) at 0x006A0DC2]
#[test]
fn the_pending_step_runs_command_pending_on_the_casters_script() {
    for what in [Use::Bolt, Use::Poultice] {
        let (answer, event, _, caster, target, item) = pending_of(what, Vec3::ZERO);
        assert_eq!(answer, Ok(()), "{what:?}");
        let event = event.expect("the caster's script ran");
        let ability = match what {
            Use::Bolt => ARCANE_BOLT,
            Use::Poultice => POULTICE,
        };
        assert_eq!(
            (event.kind, event.creator, event.target),
            (command_pending::KIND, caster, caster),
            "{what:?}"
        );
        assert_eq!(event.data.ints()[..2], [USE_ABILITY, ability], "{what:?}");
        assert_eq!(event.data.objects(), [caster, target, item], "{what:?}");
    }
}

/// When a use runs COMMAND_PENDING, the use-ability command shall immediately give it one location: the step's vector 0
/// in the caster's area, not where the target stands now. [UseAbilityPending 0x007A83F0: GetVector(0) at 0x007A846E,
/// SetVector(0) at 0x007A8523]
#[test]
fn the_pending_events_location_is_the_steps_vector() {
    let at = Vec3::new(3.0, 4.0, 0.5);
    let (_, event, _, _, _, _) = pending_of(Use::Bolt, at);
    let event = event.unwrap();
    assert_eq!(event.data.vectors().len(), 1);
    assert_eq!(
        event.data.get(crate::scripting::event_types::command_pending::AT),
        at,
        "not the target's place (10, 0, 0)"
    );
}

/// When the caster's script has answered COMMAND_PENDING, the use-ability command shall immediately allow the use only
/// at a command result of 1 (its own, else an earlier one), else fail -1; no creature -3. [UseAbilityPending
/// 0x007A83F0: LEA EAX,ESI-3 at 0x007A8432, the read at 0x007A8568 with no write before it, CMP at 0x007A864E, OR
/// EAX,-1 at 0x007A879B]
#[test]
fn the_pending_step_allows_only_a_command_result_of_1() {
    /// An id no object of the test's world has.
    const GONE: u32 = 0x7777;

    struct Row {
        case: &'static str,
        creature: bool,
        set: Option<i32>,
        earlier: i32,
        answer: Result<(), i32>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "1: allowed", creature: true, set: Some(RESULT_SUCCESS), earlier: 0, answer: Ok(()) },
        Row { case: "0: refused", creature: true, set: Some(0), earlier: RESULT_SUCCESS, answer: Err(FAILED) },
        Row { case: "2: refused", creature: true, set: Some(2), earlier: 0, answer: Err(FAILED) },
        Row { case: "-5: refused", creature: true, set: Some(-5), earlier: 0, answer: Err(FAILED) },
        Row { case: "-1: refused", creature: true, set: Some(-1), earlier: 0, answer: Err(FAILED) },
        Row { case: "none set, an earlier 1: allowed", creature: true, set: None, earlier: RESULT_SUCCESS, answer: Ok(()) },
        Row { case: "none set, an earlier 0: refused", creature: true, set: None, earlier: 0, answer: Err(FAILED) },
        Row { case: "no creature: -3, no event", creature: false, set: Some(RESULT_SUCCESS), earlier: 0, answer: Err(NOT_A_CREATURE) },
    ];
    for row in rows {
        let (mut w, caster, target) = bolt_scene();
        w.orders_mut(caster).unwrap().command_result = row.earlier; // CCCreature +0xC30
        let tail = row.set.map(answer).unwrap_or_default();
        let mut scripts = Scripts::default().with(recorder(MAGE_CORE, tail));
        let owner = if row.creature { caster } else { GONE };
        let got = rule_in(&mut w, &bolt_rows(), Some(&mut scripts), |f| {
            ability_pending(&mut f.game, owner, ARCANE_BOLT, target, OBJECT_INVALID, Vec3::ZERO)
        });
        assert_eq!(got, row.answer, "{}", row.case);
        assert_eq!(
            local_int(&w, caster, "i1").is_some_and(|ability| ability != 0),
            row.creature,
            "{}: the event ran",
            row.case
        );
    }
    assert_eq!((FAILED, NOT_A_CREATURE), (-1, -3));
}

/// After COMMAND_PENDING has run, allowed or refused, the use-ability command shall immediately tell the interface the
/// ability's quickbar toggle 0. [UseAbilityPending 0x007A83F0: SetAbilityGuiAttribute at 0x007A858A]
#[test]
fn the_pending_step_sets_the_abilitys_toggle_back_to_0() {
    for result in [RESULT_SUCCESS, 0] {
        let (mut w, caster, target) = bolt_scene();
        party_data(&mut w, caster);
        stored_status(&mut w, caster, ARCANE_BOLT, 1);
        let mut scripts = Scripts::default().with(recorder(MAGE_CORE, answer(result)));
        let _ = rule_in(&mut w, &bolt_rows(), Some(&mut scripts), |f| {
            ability_pending(&mut f.game, caster, ARCANE_BOLT, target, OBJECT_INVALID, Vec3::ZERO)
        });
        assert_eq!(interface_told(&w, caster), [(ARCANE_BOLT, 0)], "result {result}");
    }
}

/// When a use starts its cast, the use-ability command shall immediately run CAST_START on ability_core as the caster:
/// objects the caster, the item or -1, the target; ints the ability alone; no location. [UseAbility 0x007A7440:
/// 0x007A758C, 0x007A7598, 0x007A75A9, 0x007A75D3, 0x007A75DF, 0x007A7606; 0x006A0DA0; 0x0069BAC0]
#[test]
fn the_cast_start_runs_on_ability_core_with_the_item() {
    for what in [Use::Bolt, Use::Poultice] {
        let (mut w, caster, target, item, ability, rows) = match what {
            Use::Bolt => {
                let (w, caster, target) = bolt_scene();
                (w, caster, target, OBJECT_INVALID, ARCANE_BOLT, bolt_rows())
            }
            Use::Poultice => {
                let (w, hero, item) = poultice_scene(2);
                (w, hero, hero, item, POULTICE, TableRows::default().with(&ITEM_ROWS))
            }
        };
        crate::test_support::declare_recorded(&mut w, caster);
        let mut scripts = Scripts::default().with(keeper(ABILITY_CORE, Vec::new()));
        let started = rule_in(&mut w, &rows, Some(&mut scripts), |f| {
            cast_start(&mut f.game, caster, ability, target, item)
        });
        assert_eq!(started, Ok(()), "{what:?}");
        let e = local_event(&w, caster, "e").expect("ability_core ran it");
        assert_eq!(
            (e.kind, e.creator, e.target),
            (ABILITY_CAST_START, caster, caster),
            "{what:?}"
        );
        assert_eq!(e.data.objects(), [caster, item, target], "{what:?}");
        assert_eq!(e.data.ints(), [ability], "{what:?}");
        assert!(e.data.vectors().is_empty(), "{what:?}: {:?}", e.data.vectors());
    }
}

/// When a use's projectile launches, the use-ability command shall immediately run PROJECTILE_LAUNCHED on ability_core
/// as the caster, int 0 the ability, object 0 the caster alone. [the launch's event at 0x006AFB07]
#[test]
fn the_launch_runs_on_ability_core_with_the_caster_alone() {
    for what in [Use::Bolt, Use::Poultice] {
        let (mut w, caster, target, item, ability, rows) = match what {
            Use::Bolt => {
                let (w, caster, target) = bolt_scene();
                (w, caster, target, OBJECT_INVALID, ARCANE_BOLT, bolt_rows())
            }
            Use::Poultice => {
                let (w, hero, item) = poultice_scene(2);
                (w, hero, hero, item, POULTICE, TableRows::default().with(&ITEM_ROWS))
            }
        };
        let record = CastRecord {
            ability,
            target,
            item,
            ..CastRecord::RESET
        };
        crate::test_support::declare_recorded(&mut w, caster);
        let mut scripts = Scripts::default().with(keeper(ABILITY_CORE, Vec::new()));
        rule_in(&mut w, &rows, Some(&mut scripts), |f| {
            projectile_launched(&mut f.game, caster, Some(&record))
        });
        let e = local_event(&w, caster, "e").expect("ability_core ran it");
        assert_eq!(e.kind, PROJECTILE_LAUNCHED, "{what:?}");
        assert_eq!(e.data.ints().first(), Some(&ability), "{what:?}");
        assert_eq!(e.data.objects(), [caster], "{what:?}");
    }
}

/// If the caster has switched ABILITY_CAST_START or PROJECTILE_LAUNCHED off, then the use shall never run that event on
/// ability_core. [UseAbility 0x007A7440: DeliverEventScript 0x006985F0 at 0x007A7606; RaiseProjectileLaunched
/// 0x006AFA40: at 0x006AFB4C; DeliverEventScript's IsEventEnabled at 0x00698633]
#[test]
fn a_cast_start_or_launch_switched_off_is_not_run() {
    for off in [ABILITY_CAST_START, PROJECTILE_LAUNCHED] {
        let (mut w, caster, target) = bolt_scene();
        w.script_state_mut(caster).unwrap().disabled_events.insert(off);
        let record = CastRecord {
            ability: ARCANE_BOLT,
            target,
            ..CastRecord::RESET
        };
        let mut scripts = Scripts::default().with(keeper(ABILITY_CORE, Vec::new()));
        rule_in(&mut w, &bolt_rows(), Some(&mut scripts), |f| {
            if off == ABILITY_CAST_START {
                assert_eq!(
                    cast_start(&mut f.game, caster, ARCANE_BOLT, target, OBJECT_INVALID),
                    Ok(())
                );
            } else {
                projectile_launched(&mut f.game, caster, Some(&record));
            }
        });
        assert_eq!(
            local_event(&w, caster, "e").map(|e| e.kind),
            Some(0),
            "{off} switched off: not run, the declared event as it was"
        );
    }
}

/// When an item ability's cast impact is raised, the use-ability command shall immediately queue CAST_IMPACT to the
/// caster with objects the caster, the item and the target. [UseAbility 0x007A7440: 0x007A75A9, 0x007A75D3; the
/// impact's event 0x006AF5D0]
#[test]
fn an_item_abilitys_impact_carries_its_item() {
    let (mut w, hero, item) = poultice_scene(2);
    w.clock_mut().now = 1.0;
    with_cast_record(
        &mut w,
        hero,
        CastRecord {
            ability: POULTICE,
            target: hero,
            item,
            ..CastRecord::RESET
        },
    );
    rule_with(&mut w, &TableRows::default().with(&ITEM_ROWS), |f| {
        cast_impact(&mut f.game, hero);
    });
    let queued = due(&mut w);
    assert_eq!(
        queued.first().map(|e| (e.0, e.2.clone())),
        Some((hero, vec![hero, item, hero]))
    );
}

/// When a use completes, the use-ability command shall at the next update queue COMMAND_COMPLETE with ints the
/// command's type, the status and the ability, and none before. [StepCommands 0x0073D320]
#[test]
fn a_completed_use_is_told_at_the_next_step_with_its_ability() {
    let (mut w, caster, _) = bolt_scene();
    w.complete(&crate::game::NoTables, caster, 1);
    assert!(due(&mut w).is_empty(), "nothing before the step");
    w.advance_step(&crate::game::NoTables); // StepCommands 0x0073D320's head
    assert_eq!(
        told_of(&mut w, COMMAND_COMPLETE),
        [(caster, vec![USE_ABILITY, 1, ARCANE_BOLT])]
    );
}
