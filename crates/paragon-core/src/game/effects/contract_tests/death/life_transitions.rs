use super::*;
use crate::ai::ai_level::ai_level;
use crate::game::combat::aoe::EXIT;

/// An active creature standing in a trigger ([`in_a_trigger`]).
fn standing_in_a_trigger() -> (World, u32, u32) {
    in_a_trigger(true)
}

/// The creature's health written to 0 by its stats' writer, which tells it (the health handler's death).
fn kill(w: &mut World, c: u32) {
    set_health(w, c, 0.0);
}

/// The creature's health written above 0 by its stats' writer (the health handler's revive).
fn revive(w: &mut World, c: u32) {
    set_health(w, c, 10.0);
}

/// The creature's health written to `value` by its stats' writer, which tells it.
fn set_health(w: &mut World, c: u32, value: f32) {
    use crate::game::combat::HEALTH;
    use crate::world::properties::CURRENT;
    rule(w, None, |f| {
        crate::world::creature::life::set_property(&mut f.game, c, HEALTH, CURRENT, value);
    });
}

/// A creature across a straight route. The tests ask the grid directly before any frame sync.
fn blocking_route() -> (World, u32) {
    use crate::ai::pathfinding::{CreatureStamp, grid::WalkGrid};
    let (mut w, area) = world();
    let mut grid = WalkGrid::test_grid(vec![1; 400], 20);
    let at = grid.centre(10, 10);
    let c = creature(&mut w, area, 0, at);
    w.set_dead_for_test(c, false);
    w.activity_mut(c).unwrap().active = true;
    grid.place_creature(
        c,
        CreatureStamp {
            position: at.xy(),
            personal_space: crate::game::combat::attack::reach::APPEARANCE_RADIUS,
            ghost: false,
            soft: false,
        },
    );
    crate::test_support::give_walk_grid(&mut w, c, grid);
    assert!(!can_cross(&w, c));
    (w, c)
}

fn can_cross(w: &World, c: u32) -> bool {
    let grid = w.walk_grid_of(c).unwrap();
    grid.direct(
        grid.centre(10, 2).xy(),
        grid.centre(10, 17).xy(),
        crate::ai::pathfinding::Mover::default(),
    )
}

/// SEffectsHolder_OnDeath lifts the obstacle at 0x006B365E unless DecayBehaviour is 2 (0x006B364A).
#[test]
fn obstacle_at_death_opens_the_route_unless_the_corpse_stays() {
    struct Decay(i32);
    impl Data for Decay {
        fn decay_behaviour(&self, _: i32) -> Option<i32> {
            Some(self.0)
        }
    }
    for decay in [2, 0] {
        let (mut w, c) = blocking_route();
        rule(&mut w, Some(&Decay(decay)), |f| {
            crate::world::creature::life::set_current_health(&mut f.game, c, 0, true);
        });
        assert!(w.creature_dead(c));
        assert_eq!(can_cross(&w, c), decay != 2, "decay {decay}");
        let moved = w.walk_grid_of(c).unwrap().centre(14, 10);
        crate::world::placement::set_position(&mut w, &Decay(decay), c, moved, false);
        assert!(can_cross(&w, c), "moving the corpse lifts the original obstacle");
        assert!(w.walk_grid_of(c).unwrap().creature_stamp(c).is_none());
    }
}

/// SEffectsHolder_OnRevive calls PlaceObstacle (0x006B36A4), gated by the active byte.
#[test]
fn obstacle_at_revival_closes_the_route_only_for_an_active_creature() {
    for active in [false, true] {
        let (mut w, c) = blocking_route();
        kill(&mut w, c);
        // Start from the expected death footprint to exercise revival independently.
        w.walk_grid_of_mut(c).unwrap().lift_creature(c);
        w.activity_mut(c).unwrap().active = active;
        revive(&mut w, c);
        assert!(!w.creature_dead(c));
        assert_eq!(can_cross(&w, c), !active, "active {active}");
    }
}

#[test]
fn obstacle_at_simulated_death_returns_only_after_the_last_release() {
    let (mut w, c) = blocking_route();
    two_simulated_deaths(&mut w, c);
    let handles = get_effects(&mut w, c);
    assert_eq!(handles.len(), 2);
    assert!(can_cross(&w, c));
    remove_handle(&mut w, c, handles[0].clone());
    assert!(can_cross(&w, c));
    remove_handle(&mut w, c, handles[1].clone());
    assert!(!can_cross(&w, c));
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
    removed(&mut w, p, 953);
    assert!(
        crate::test_support::switches_written(&w).is_empty(),
        "the hook is a creature's: a placeable revives nothing"
    );
}
