use super::*;
use crate::game::effects::animation::{executing_effect, update_execute_effect};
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
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    assert!(!w.is_dead(v), "the apply writes no health");
    begin_death_step(&mut w, v);
    assert!(w.is_dead(v), "the first update writes it");
    w.set_dead_for_test(v, false);
    tick(&mut w, Some(&DeathClip));
    assert!(w.is_dead(v), "a healed creature is brought down again");
}

/// When a dying holder's step runs out, the death sub-action shall at that update run EVENT_TYPE_DEATH (4) once on the
/// holder's script, created by the death effect's creator. [ExecuteEffect 0x007AAC10: 0x007AB417, 0x007AB461, the
/// creator +0x40 at 0x007AB469, RunEventScript at 0x007AB485. The fixture supplies a timed step via `play_death`.]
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
    const CASES: [Case; 4] = [
        Case { case: "a script's death", give: |w, k, v| (scripted_death(w, k, v), k), clip: 1.5, at: 3 },
        Case { case: "a deathblow's", give: |w, k, v| (deathblow_on(w, k, v), k), clip: 1.0, at: 2 },
        Case { case: "the creature's own", give: |w, _, v| (own_death(w, v), v), clip: 0.5, at: 1 },
        Case { case: "a clip of no length is out at the next update", give: |w, k, v| (scripted_death(w, k, v), k), clip: 0.0, at: 1 },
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

/// A host with a 1500 ms death clip.
struct DeathClip;
impl Data for DeathClip {
    fn animation_step_length(&self, _: &World, _: u32, _: i32) -> i32 {
        1500
    }
}

/// The first grant starts ExecuteEffect and plays the clip. Only later grants count against it.
fn begin_death_step(w: &mut World, v: u32) {
    w.update_object_timer(v);
    rule_with(w, Some(&DeathClip), &mut recorder(), |f| {
        crate::game::carry_out::step_object_commands(&mut f.game, v, 50.0);
    });
    assert!(executing_effect(w, v));
}

/// ExecuteEffect (0x007AB40F) checks RemainingMs on the same tick that the step reaches its length.
/// The host reads the clip in milliseconds. Converting 1500 through f32 seconds rounds it above 1.5.
#[test]
fn death_runs_on_the_last_millisecond_of_the_actors_step() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    begin_death_step(&mut w, v);
    for frame in 1..=4 {
        tick(&mut w, Some(&DeathClip));
        assert_eq!(w.activity(v).unwrap().timer.step_ms(), 500);
        if frame == 3 {
            assert_eq!(heard(&mut w, v), [death_heard(killer)]);
        } else {
            assert!(heard(&mut w, v).is_empty(), "unexpected event at step {frame}");
        }
    }
}

fn scripted_death(w: &mut World, killer: u32, v: u32) -> u32 {
    apply_by(w, Some(&DeathClip), killer, v, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    v
}

fn deathblow_on(w: &mut World, killer: u32, v: u32) -> u32 {
    rule(w, None, |f| {
        crate::game::effects::death::deathblow_death(&mut f.game, killer, v, 0, 0);
    });
    v
}

/// ExecuteEffectStart (0x00742B98..0x00742BA1) only adds sub-action 51 for a creature.
#[test]
fn a_placeables_death_effect_starts_an_empty_command_and_leaves_its_health_alone() {
    let mut w = World::default();
    let killer = drawn(&mut w, "");
    let p = placeable(&mut w);
    w.script_state_mut(p).unwrap().script = "recorder".into();
    declare_heard(&mut w, p);
    apply_by(&mut w, None, killer, p, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    assert!(animation_queued(&w, p));
    rule_with(&mut w, Some(&DEATH_ROWS), &mut recorder(), |f| {
        crate::game::carry_out::step_object_commands(&mut f.game, p, 50.0);
    });
    assert!(w.finished(p));
    assert_eq!(w.health_of(p), 10);
    assert!(heard(&mut w, p).is_empty());
    assert!(w.pending_death(p).is_none(), "no death step can finish for a placeable");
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

/// A script can apply death after UpdateEffects but before StepCommands. An actor
/// without a clip still reaches SetCurrentHealth (0x007AB33B) before DEATH in that grant.
#[test]
fn a_zero_length_death_drops_health_in_the_first_command_grant() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    assert!(!w.is_dead(v));
    rule_with(&mut w, Some(&DEATH_ROWS), &mut recorder(), |f| {
        crate::game::carry_out::step_object_commands(&mut f.game, v, 50.0);
    });
    assert_eq!(heard(&mut w, v), [death_heard(killer)]);
    assert!(w.is_dead(v), "the death step ended while its owner was alive");
}

/// ApplyEffect (0x007A0E30) waits for an inactive target. When SetObjectActive
/// resumes its effects (0x006978F0), this is the death handler's first run.
#[test]
fn a_scripted_death_given_while_inactive_runs_once_on_activation() {
    use crate::scripting::commands::names::SET_OBJECT_ACTIVE;
    let (mut w, killer, v) = victim();
    let activate = |w: &mut World, active| {
        cmd(
            w,
            Some(&DeathClip),
            killer,
            SET_OBJECT_ACTIVE,
            &[Value::Object(v), Value::Int(active)],
        );
    };
    activate(&mut w, 0);
    assert!(!w.activity(v).unwrap().active);
    scripted_death(&mut w, killer, v);
    assert!(!the_death(&w, v).invalid);
    assert!(!w.is_dead(v));
    activate(&mut w, 1);
    assert_eq!(has_death_effect(&mut w, v, 0), 1);
    let trace = Trace::run(
        &mut w,
        |w| heard(w, v),
        |w| begin_death_step(w, v),
        4,
        |w| tick(w, Some(&DeathClip)),
    );
    trace.within_updates(3, 3, &death_heard(killer));
    assert_eq!(trace.count(&death_heard(killer)), 1);
    assert!(w.is_dead(v));
}

/// If a dying holder's ExecuteEffect is cleared before its DEATH, then the death sub-action shall never run DEATH until
/// the command begins again. [ExecuteEffect 0x007AAC10 is sub-action 51 of command 32, added at its start 0x00742B70]
#[test]
fn a_death_whose_command_is_cleared_waits_for_it() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    begin_death_step(&mut w, v);
    tick(&mut w, Some(&DeathClip));
    w.clear_all_commands(&DeathClip, v);
    assert!(!executing_effect(&w, v));
    w.clock_mut().now += 10.0;
    for _ in 0..4 {
        tick(&mut w, None);
    }
    assert!(heard(&mut w, v).is_empty(), "no DEATH with its command gone");
}

/// After a clear, the next ExecuteEffect starts the full death step again. Only time granted
/// after its first tick counts toward DEATH. [0x006BE6FF, 0x007AACD3..0x007AB30B]
#[test]
fn a_waiting_deaths_command_begun_again_restarts_its_step() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    begin_death_step(&mut w, v);
    tick(&mut w, Some(&DeathClip));
    w.clear_all_commands(&DeathClip, v);
    assert!(!executing_effect(&w, v));
    tick(&mut w, None);
    assert!(update_execute_effect(&mut w, v), "the command queued again");
    let trace = Trace::run(
        &mut w,
        |w| heard(w, v),
        |w| begin_death_step(w, v),
        4,
        |w| tick(w, Some(&DeathClip)),
    );
    trace.within_updates(3, 3, &death_heard(killer));
    assert_eq!(trace.count(&death_heard(killer)), 1);
}

/// After a holder's DEATH has run, the death sub-action shall never run it again, though its ExecuteEffect is cleared
/// and begun again. [ExecuteEffect 0x007AAC10: flag 3 read at 0x007AB3BD-0x007AB3D6 holds DEATH back at 0x007AB40F]
#[test]
fn death_runs_no_second_time_for_a_command_begun_again() {
    let (mut w, killer, v) = victim();
    scripted_death(&mut w, killer, v);
    play_death(&mut w, v, 0.0);
    tick(&mut w, None);
    assert_eq!(heard(&mut w, v), [death_heard(killer)], "DEATH ran");
    w.clear_all_commands(&crate::game::NoTables, v);
    assert!(update_execute_effect(&mut w, v));
    begin_death_step(&mut w, v);
    assert!(w.deaths().dying.is_empty(), "nothing waits");
    w.clock_mut().now += 10.0;
    tick(&mut w, None);
    assert!(heard(&mut w, v).is_empty());
}

/// A frozen holder receives no death step. Its first update after release grants the elapsed
/// time to ExecuteEffect (0x007AB313), enough here to finish the step and deliver DEATH.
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
