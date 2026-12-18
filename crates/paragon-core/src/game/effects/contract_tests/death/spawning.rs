use super::*;
use crate::game::combat::aoe::ENTER;
use crate::game::effects::DURATION_EQUIPPED;
use crate::game::effects::death::SPAWNED_DEAD_MARK;

/// The valid SimulateDeath effects of `c`.
fn simulated(w: &World, c: u32) -> Vec<EffectData> {
    let effects = list_of(w, c).iter();
    effects
        .filter(|e| e.kind == TYPE_SIMULATE_DEATH && !e.invalid)
        .cloned()
        .collect()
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
    w.script_state_mut(c).unwrap().script = "recorder".into();
    declare_heard(&mut w, c);
    crate::ai::ai_level::set_ai_level(&mut w, c, 0);
    let mut scripts = recorder();
    for _ in 0..6 {
        rule_with(&mut w, None, &mut scripts, |f| {
            crate::frame::update_creatures(&mut f.game, 500.0, false, &crate::frame::OpenHost, &mut |f, object| {
                let ms = f.world.update_ms(object, 500.0);
                crate::game::carry_out::step_object_commands(f, object, ms);
            });
        });
    }
    assert_eq!(
        w.mod_core_events_mut().take_creature_died(),
        [crate::modding::CreatureDiedRecord { creature: c, killer: c }]
    );
    let locals = &w.script_state(c).unwrap().locals;
    assert_eq!(
        locals.ints.get("kind"),
        Some(&crate::scripting::event_types::death::KIND)
    );
    assert_eq!(locals.objects.get("creator"), Some(&c));
    assert!(crate::game::effects::animation::executing_effect(&w, c));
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
    struct Listed {
        id: i32,
        kind: i32,
        duration_type: i32,
    }

    let (mut w, c) = spawned(-1);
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
    assert!(!w.activity(c).unwrap().active);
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
