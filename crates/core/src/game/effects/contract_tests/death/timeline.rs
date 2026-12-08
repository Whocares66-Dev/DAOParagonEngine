use super::*;
use crate::game::effects::animation::update_execute_effect;
use crate::game::effects::death::play_death;
use crate::game::party::membership::{ACTIVE, join_new_game};
use crate::game::party::selection::selection;
use crate::scripting::commands::names::SET_FOLLOWER_STATE;

/// events_h's `EVENT_TYPE_DEATH`, as the recorder keeps it.
const EVENT_DEATH: i32 = 4;

/// apr_base's DecayBehaviour: appearance 2 keeps its corpse's physics controller (2); any other decays (0).
struct DecayRows;

impl Data for DecayRows {
    fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
        Some(if appearance == 2 { 2 } else { 0 })
    }
}

/// An event the recorder kept on its object: its type and creator.
#[derive(Debug, PartialEq)]
struct Heard {
    kind: i32,
    creator: u32,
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
        crate::game::effects::death::deathblow_death(&mut f.game, killer, v, 0, 0);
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
    own_death(&mut w, hero);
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
        own_death(&mut w, v);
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
