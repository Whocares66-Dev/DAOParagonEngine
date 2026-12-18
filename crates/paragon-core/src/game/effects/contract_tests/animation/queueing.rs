//! How an effect queues its execute-effect command.

use super::*;
use crate::game::commands::{PLAY_ANIMATION, USE_ABILITY};

/// Fixture: the abilities of the two uses the execute-effect command clears (an Overwhelm's, a Cone of Cold's).
const OVERWHELM_USE: i32 = 90129;

/// A top effect of the stun's type with an animation (7), a priority (5), the duration type given and a creator (9).
fn shown_of_duration(duration_type: i32) -> EffectData {
    EffectData {
        id: 1,
        kind: STUN,
        animation: 7,
        priority: 5,
        duration_type,
        creator: 9,
        ..EffectData::default()
    }
}

/// The creature's update queuing an execute-effect command for `e`, its only effect: the command it got.
fn queued_for(w: &mut World, c: u32, e: EffectData) -> CommandData {
    w.effects_mut(c).unwrap().push(e);
    assert!(update_execute_effect(w, c));
    commands_of(w, c)[0].clone()
}

/// An effect of a scripted type (1014) with an animation row and `priority`, as `GetAnimationPriority` (0x00A65380)
/// reads it.
fn animated(duration_type: i32, priority: i32) -> EffectData {
    EffectData {
        animation: 148,
        priority,
        ..held(1014, duration_type, 0, OBJECT_INVALID, FIRST_ID)
    }
}

/// The holder's slot 0x1C (`QueueEffectAnimation` 0x006977C0) for `e` on `object`.
fn queue_effect_animation(world: &mut World, object: u32, e: &EffectData) {
    rule(world, None, |f| {
        crate::game::effects::animation::execute_effect(&mut f.game, object, e);
    });
}

/// One case of a queuing: the effect, and whether a top above it is listed first.
struct QueueCase {
    case: &'static str,
    e: EffectData,
    under_a_top: bool,
}

/// When an effect whose animation ranks above 0 is applied to an object with no execute-effect command, the
/// execute-effect sub-action shall immediately queue one on it, static, whatever the effect's duration type.
/// [CCObject::QueueEffectAnimation 0x006977C0, the `JZ` at 0x00697817; QueueExecuteEffect 0x00695F20]
#[test]
fn an_effect_whose_animation_ranks_queues_execute_effect_where_none_is() {
    #[rustfmt::skip]
    let cases = [
        QueueCase { case: "a temporary one", e: animated(DURATION_TEMPORARY, 3), under_a_top: false },
        QueueCase { case: "a permanent one", e: animated(DURATION_PERMANENT, 3), under_a_top: false },
        QueueCase { case: "an instant one", e: animated(DURATION_INSTANT, 3), under_a_top: false },
        QueueCase { case: "a death, which ranks 999", e: animated(DURATION_DEATH, 0), under_a_top: false },
        QueueCase { case: "a temporary one under a higher top", e: animated(DURATION_TEMPORARY, 3), under_a_top: true },
        QueueCase { case: "an instant one under a higher top", e: animated(DURATION_INSTANT, 3), under_a_top: true },
        QueueCase { case: "a death under a higher top", e: animated(DURATION_DEATH, 0), under_a_top: true },
    ];
    for QueueCase { case, e, under_a_top } in cases {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        if under_a_top {
            *w.effects_mut(c).unwrap() = vec![animated(DURATION_PERMANENT, 2000)].into();
        }
        queue_effect_animation(&mut w, c, &e);
        assert_eq!(execute_effects(&w, c), 1, "{case}");
        let front = commands_of(&w, c).front().map(|q| (q.kind, q.is_static));
        assert_eq!(front, Some((EXECUTE_EFFECT, true)), "{case}");
    }
    // Any object: every CCObject makes the effects list (`CCObject::CCObject` 0x00699A13, tested at 0x006977C3).
    let mut w = World::default();
    let module = w.module();
    let p = w.add(ObjectType::Placeable, "p", "p", module, Vec3::ZERO);
    queue_effect_animation(&mut w, p, &animated(DURATION_TEMPORARY, 3));
    assert_eq!(execute_effects(&w, p), 1, "a placeable");
    let rows = overwhelm_rows();
    let q = w.add(ObjectType::Placeable, "q", "q", module, Vec3::ZERO);
    w.script_state_mut(q).unwrap().script = "keeper".into();
    apply_by(&mut w, Some(&rows), q, q, OVERWHELMING, DURATION_TEMPORARY, 2.0);
    assert_eq!(execute_effects(&w, q), 1, "a placeable given the overwhelm by a script");
}

/// If an effect's animation priority is 0 or below, then the execute-effect sub-action shall never queue an
/// execute-effect command for it. [QueueEffectAnimation 0x006977C0, the `JLE` at 0x00697807]
#[test]
fn an_effect_whose_animation_does_not_rank_queues_nothing() {
    let no_row = EffectData {
        animation: 0,
        ..animated(DURATION_INSTANT, 5)
    };
    let cases = [
        ("an instant one at priority 0", animated(DURATION_INSTANT, 0)),
        ("a temporary one below 0", animated(DURATION_TEMPORARY, -3)),
        ("a scripted type with no animation", no_row),
    ];
    for (case, e) in cases {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        assert!(animation_priority(&e) <= 0, "{case}");
        queue_effect_animation(&mut w, c, &e);
        assert_eq!(execute_effects(&w, c), 0, "{case}");
    }
    // A damage effect a script applies: no row, no priority; the command under way stays.
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    w.orders_mut(c).unwrap().current = Some(command(WAIT));
    apply_by(
        &mut w,
        Some(&overwhelm_rows()),
        c,
        c,
        TYPE_DAMAGE,
        DURATION_TEMPORARY,
        3.0,
    );
    assert_eq!(
        w.orders(c).unwrap().current.as_ref().map(|q| q.kind),
        Some(WAIT),
        "a damage effect"
    );
    assert!(w.orders(c).unwrap().commands.is_empty(), "a damage effect");
}

/// One case of an object with an execute-effect command: the top's priority (none listed), the effect, and whether a
/// second is queued.
struct BusyCase {
    case: &'static str,
    top: Option<i32>,
    e: EffectData,
    another: bool,
}

/// While an object has an execute-effect command current or queued, the execute-effect sub-action shall queue another
/// only for an instant effect ranking at or above its top. [QueueEffectAnimation 0x006977C0: 0x006977DA, 0x006977E4,
/// the `JGE` at 0x006977F7]
#[test]
fn with_an_execute_effect_there_only_an_instant_at_or_above_the_top_queues_another() {
    #[rustfmt::skip]
    let cases = [
        BusyCase { case: "a temporary one far above the top", top: Some(1), e: animated(DURATION_TEMPORARY, 500), another: false },
        BusyCase { case: "a permanent one far above the top", top: Some(1), e: animated(DURATION_PERMANENT, 500), another: false },
        BusyCase { case: "an instant one equal to the top", top: Some(5), e: animated(DURATION_INSTANT, 5), another: true },
        BusyCase { case: "an instant one above the top", top: Some(5), e: animated(DURATION_INSTANT, 6), another: true },
        BusyCase { case: "an instant one below the top", top: Some(5), e: animated(DURATION_INSTANT, 4), another: false },
        BusyCase { case: "an instant one with no effect listed", top: None, e: animated(DURATION_INSTANT, 50), another: false },
        BusyCase { case: "an instant one over one that does not rank", top: Some(0), e: animated(DURATION_INSTANT, 50), another: false },
    ];
    for BusyCase { case, top, e, another } in cases {
        for queued in [false, true] {
            let mut w = World::default();
            let c = drawn(&mut w, "");
            if let Some(priority) = top {
                *w.effects_mut(c).unwrap() = vec![animated(DURATION_PERMANENT, priority)].into();
            }
            let o = w.orders_mut(c).unwrap();
            if queued {
                o.commands.push_back(execute_effect_command());
            } else {
                o.current = Some(execute_effect_command());
            }
            queue_effect_animation(&mut w, c, &e);
            let want = if another { 2 } else { 1 };
            assert_eq!(execute_effects(&w, c), want, "{case}, the first queued {queued}");
        }
    }
    // A death applied by a script to a creature whose 32 is under way: not instant, so nothing is queued and so nothing
    // cleared (the death handler's slot 0x1C, 0x007A13EC).
    let mut w = World::default();
    let killer = drawn(&mut w, "");
    let victim = drawn(&mut w, "keeper");
    let rows = overwhelm_rows();
    apply_by(&mut w, Some(&rows), victim, victim, STUN, DURATION_TEMPORARY, 4.0);
    w.start_next(victim, &crate::game::NoTables);
    w.add_command(victim, command(WAIT));
    apply_by(&mut w, Some(&rows), killer, victim, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    assert!(!w.is_dead(victim));
    rule(&mut w, Some(&rows), |f| {
        crate::game::carry_out::step_object_commands(&mut f.game, victim, 16.0);
    });
    assert!(w.is_dead(victim));
    let current = current_of(&w, victim).map(|q| q.kind);
    assert_eq!(current, Some(EXECUTE_EFFECT), "a death: the 32 under way shows it");
    assert_eq!(queue_kinds(&w, victim), [WAIT], "a death: the queue kept");
}

/// When an execute-effect command is queued, the execute-effect sub-action shall immediately put it in front, static
/// and not the player's, the command under way and each queued command not static dropped. [QueueExecuteEffect
/// 0x00695F20: 0x00695FB0 to 0x00695FB6; QueueNewCommand 0x0073D000 with commands.gda's add behaviour 2]
#[test]
fn the_execute_effect_is_queued_in_front_static_over_a_hard_clear() {
    let mut w = world_with_commands();
    let c = idle(&mut w);
    let behind = CommandData {
        is_static: true,
        ..command(WAIT)
    };
    w.orders_mut(c).unwrap().commands.push_back(behind);
    let queued = queued_for(&mut w, c, shown_of_duration(DURATION_TEMPORARY));
    assert_eq!(
        queue_kinds(&w, c),
        [EXECUTE_EFFECT, WAIT],
        "in front of a static command"
    );
    assert!(queued.is_static && !queued.player_issued, "static, not the player's");
    let mut w = world_with_commands();
    let c = idle(&mut w);
    let kept = CommandData {
        is_static: true,
        ..command(PLAY_ANIMATION)
    };
    let o = w.orders_mut(c).unwrap();
    o.current = Some(command(WAIT));
    o.commands.push_back(command(ATTACK));
    o.commands.push_back(kept);
    queued_for(&mut w, c, shown_of_duration(DURATION_TEMPORARY));
    assert!(current_of(&w, c).is_none(), "the command under way dropped");
    assert_eq!(
        queue_kinds(&w, c),
        [EXECUTE_EFFECT, PLAY_ANIMATION],
        "the static one kept"
    );
    // Taken as current, the 32 is static: a later hard clear leaves it (ClearCurrentCommand 0x0073C730).
    w.start_next(c, &crate::game::NoTables);
    crate::game::commands::queue::queue_command_front(&mut w, c, command(WAIT), 2);
    let current = current_of(&w, c).map(|q| q.kind);
    assert_eq!(current, Some(EXECUTE_EFFECT), "under way, it stays");
}

/// One case of a use cleared: the tables, the effect's type and seconds, and the ability used.
struct UseCase {
    case: &'static str,
    rows: Fixture,
    kind: i32,
    seconds: f32,
    ability: i32,
}

/// When an execute-effect command is queued over a use of an ability under way, the execute-effect sub-action shall
/// immediately queue COMMAND_COMPLETE for the use with COMMAND_FAILED_COMMAND_CLEARED and the ability.
/// [QueueExecuteEffect 0x00695F20, ClearAllCommands(1, 0); the werewolf lair's casters, #213; Cone of Cold in Eluvian,
/// 2026-10-30]
#[test]
fn an_execute_effect_queued_over_a_use_ends_it_cleared() {
    #[rustfmt::skip]
    let cases = [
        UseCase { case: "the Overwhelm's caster", rows: overwhelm_rows(), kind: OVERWHELMING, seconds: 2.0, ability: OVERWHELM_USE },
        UseCase { case: "a cone's caster", rows: cone_rows(), kind: CONE_CASTING, seconds: 1.5, ability: CONE_USE },
    ];
    for UseCase {
        case,
        rows,
        kind,
        seconds,
        ability,
    } in cases
    {
        let mut w = world_with_commands();
        let caster = drawn(&mut w, "keeper");
        w.orders_mut(caster).unwrap().current = Some(CommandData {
            kind: USE_ABILITY,
            ints: vec![ability],
            ..Default::default()
        });
        w.orders_mut(caster).unwrap().commands.push_back(command(WAIT));
        apply_by(&mut w, Some(&rows), caster, caster, kind, DURATION_TEMPORARY, seconds);
        assert!(w.orders(caster).unwrap().current.is_none(), "{case}");
        assert_eq!(
            w.orders(caster).unwrap().previous.as_ref().map(|q| q.kind),
            Some(USE_ABILITY),
            "{case}"
        );
        assert_eq!(queue_kinds(&w, caster), [EXECUTE_EFFECT], "{case}: the wait dropped");
        let (_, q) = w.next_due_to().unwrap();
        assert_eq!(q.event.kind, COMMAND_COMPLETE, "{case}");
        assert_eq!(q.event.data.ints(), [USE_ABILITY, CLEARED, ability], "{case}");
    }
}

/// One case of a command's data: the effect, and the ints and objects the command carries.
struct DataCase {
    case: &'static str,
    e: EffectData,
    ints: Vec<i32>,
    objects: Vec<u32>,
}

/// When an execute-effect command is queued for an instant effect, the execute-effect sub-action shall immediately give
/// it int 1 the animation, int 2 the rank and object 1 the creator, else nothing. [QueueExecuteEffect 0x00695F20:
/// 0x00695F71 to 0x00695FA9; Stub::GetDword_0x34 0x00A53690]
#[test]
fn an_instant_effects_execute_effect_carries_its_animation_rank_and_creator() {
    let feign = EffectData {
        duration_type: DURATION_INSTANT,
        ..ranked(1, 250, 997)
    };
    #[rustfmt::skip]
    let cases = [
        DataCase { case: "an instant one", e: shown_of_duration(DURATION_INSTANT), ints: vec![0, 7, 5], objects: vec![OBJECT_INVALID, 9] },
        DataCase { case: "an instant feign death", e: feign, ints: vec![0, 250, 997], objects: vec![OBJECT_INVALID, 0] },
        DataCase { case: "a temporary one", e: shown_of_duration(DURATION_TEMPORARY), ints: vec![], objects: vec![] },
        DataCase { case: "a permanent one", e: shown_of_duration(DURATION_PERMANENT), ints: vec![], objects: vec![] },
    ];
    for DataCase { case, e, ints, objects } in cases {
        let mut w = World::default();
        let c = idle(&mut w);
        let queued = queued_for(&mut w, c, e);
        assert_eq!((queued.ints, queued.objects), (ints, objects), "{case}");
    }
    // A second for an instant knockdown ranking with the top, while the first is under way.
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let rows = overwhelm_rows();
    apply_by(&mut w, Some(&rows), c, c, STUN, DURATION_TEMPORARY, 4.0);
    w.start_next(c, &crate::game::NoTables);
    rule(&mut w, Some(&rows), |f| {
        let mut knock = crate::game::effects::record::new_effect(f.game.world, f.game.tables, KNOCKDOWN, 77);
        knock.duration_type = DURATION_INSTANT;
        crate::game::effects::animation::execute_effect(&mut f.game, c, &knock);
    });
    assert_eq!(
        w.orders(c).unwrap().current.as_ref().map(|q| q.kind),
        Some(EXECUTE_EFFECT),
        "the first under way"
    );
    let second = (
        w.orders(c).unwrap().commands[0].ints.clone(),
        w.orders(c).unwrap().commands[0].objects.clone(),
    );
    assert_eq!(second, (vec![0, 148, 981], vec![OBJECT_INVALID, 77]), "the knockdown's");
}
