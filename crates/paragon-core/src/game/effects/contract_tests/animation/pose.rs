//! Animation and impacts played by the execute-effect sub-action.

use super::*;
use crate::game::commands::SUBACTION_EXECUTE_EFFECT;
use crate::game::effects::animation::{
    effect_start_row, execute_effect_subaction, executing_effect_subactions, pose_end_row,
};

/// When the execute-effect sub-action starts a pose, the execute-effect sub-action shall begin a creature already in
/// the effect's animation state at that state's loop, unless the effect's flag 0 asks for the clip.
/// [CSSubActionHandler::ExecuteEffect 0x007AAC10 at 0x007AACFD; SkipToStateLoop 0x00696060]
#[test]
fn a_pose_starts_at_its_states_loop_for_a_creature_already_in_the_state() {
    struct Case {
        case: &'static str,
        current: i32,
        flag: i32,
        row: i32,
    }

    let rows = overwhelm_tables(
        TableRows::default()
            .int(ANY, "State", 2019, 2)
            .int(ANY, "State", 2020, 2)
            .int(ANY, "State", 2053, 2)
            .int(ANY, "TransitionTo", 2019, 2020)
            .int(ANY, "Type", 2020, 1),
    );
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "the same state: its loop", current: 2053, flag: 0, row: 2020 },
        Case { case: "another state: the clip", current: 1, flag: 0, row: 2019 },
        Case { case: "the same state, flag 0 set: the clip itself", current: 2053, flag: 1, row: 2019 },
    ];
    for Case {
        case,
        current,
        flag,
        row,
    } in cases
    {
        let mut w = World::default();
        let c = drawn(&mut w, "c");
        w.effects_mut(c).unwrap().push(EffectData {
            kind: OVERWHELMING,
            animation: 2019,
            priority: 10,
            engine: DataArrays::from(Lists {
                flags: vec![flag],
                ..Default::default()
            }),
            ..Default::default()
        });
        assert_eq!(effect_start_row(&w, c, &rows, current), Some(row), "{case}");
    }
}

/// When a pose's effect is gone, the execute-effect sub-action shall immediately give the host as the pose's last row
/// its row's TransitionTo, the next one past a row that loops, and the pause row where the chain gives none.
/// [CSSubActionHandler::ExecuteEffect 0x007AAC10]
#[test]
fn a_pose_ends_on_its_transition_past_a_loop_or_the_pause() {
    // The holder's model has the clip of row 21 in a tree whose node plays once, though its Type says it loops: whether
    // it loops is the holder's (`CCObject::IsAnimationLooping` 0x00695390, the tree's flag before the table), so the
    // pose ends on it.
    struct OnceNode;
    impl Data for OnceNode {
        fn m2da_int(&self, table: i32, column: &str, row: i32, file: &str) -> Option<i32> {
            Data::m2da_int(&ROWS, table, column, row, file)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::tables::anim_base::ID && column == "AnimName").then(|| format!("anim{row}"))
        }
        fn clip_loops(&self, _: &crate::animation::trees::TreeSet, row: i32) -> crate::animation::ClipNodeLoops {
            Some(Some(row != 21))
        }
    }

    const ROWS: Tables = Tables {
        ints: &[
            (crate::tables::anim_base::ID, "TransitionTo", 10, 11),
            (crate::tables::anim_base::ID, "TransitionTo", 20, 21),
            (crate::tables::anim_base::ID, "Type", 21, 1),
            (crate::tables::anim_base::ID, "TransitionTo", 21, 22),
            (crate::tables::anim_base::ID, "TransitionTo", 40, 41),
            (crate::tables::anim_base::ID, "Type", 41, 1),
        ],
        ..Tables::NONE
    };
    struct Case {
        case: &'static str,
        row: i32,
        end: i32,
    }
    #[rustfmt::skip]
    let cases: [Case; 4] = [
        Case { case: "its TransitionTo", row: 10, end: 11 },
        Case { case: "once more past a loop", row: 20, end: 22 },
        Case { case: "no TransitionTo: the pause", row: 30, end: PAUSE_ROW },
        Case { case: "a loop with none after it: the pause", row: 40, end: PAUSE_ROW },
    ];
    let (w, c) = listing(Vec::new());
    for Case { case, row, end } in cases {
        assert_eq!(pose_end_row(&w, &ROWS, c, row), end, "{case}");
    }
    assert_eq!(pose_end_row(&w, &OnceNode, c, 20), 21, "the tree's node plays once");
}

/// A pose clip of the tests, begun at 10.0 s.
/// When a save writes a creature's execute-effect command, the execute-effect sub-action shall write its sub-action 51
/// as ints [type, 0, 0, 0, 0, ability], object 3 the creator, flag 1 set for a raised death and flag 3 for a sync
/// effect (a death whose script integer 0, its row, is above 0: a deathblow's), each on its own, and none with nothing
/// shown. [SubAction::Write 0x00743C70; CSSubActionHandler::ExecuteEffect 0x007AAC10, 0x007AAF4C..0x007AAF7F
/// (`SetFlag(3, IsSync())`), 0x007AB3D4, 0x007AB3F8; CGameEffect::IsSync 0x00A653D0; a vanilla save of the elven ruins'
/// skeletons]
#[test]
fn a_saved_execute_effect_holds_the_sub_action_of_the_shown_effect() {
    let mut w = World::default();
    let c = idle(&mut w);
    assert!(execute_effect_subaction(&w, c).is_none(), "nothing shown: none");
    let shown = EffectData {
        ability: CONE_USE,
        creator: c,
        ..ranked(1, 250, 997)
    };
    w.effects_mut(c).unwrap().push(shown);
    let sub = execute_effect_subaction(&w, c).expect("a feign death shows");
    assert_eq!(sub.kind, SUBACTION_EXECUTE_EFFECT);
    assert_eq!(sub.data.ints(), [FEIGN_DEATH, 0, 0, 0, 0, CONE_USE]);
    assert_eq!(sub.data.flags().iter().map(|f| *f != 0).collect::<Vec<_>>(), [false; 4]);
    assert_eq!(sub.data.objects()[3], c);
    // A death that is no sync death (its script integer 0, the row, is 0): its flags clear until DEATH is raised, then
    // flag 1 alone, [0, 1, 0, 0]. A sync death, a deathblow's (the row above 0), has flag 3 too, raised or not.
    let mut w = World::default();
    let c = idle(&mut w);
    let death = EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        ..ranked(1, 999, 0)
    };
    w.effects_mut(c).unwrap().push(death);
    let flags = |w: &World| {
        execute_effect_subaction(w, c)
            .unwrap()
            .data
            .flags()
            .iter()
            .map(|f| *f != 0)
            .collect::<Vec<_>>()
    };
    for (row, raised, written, case) in [
        (0, 0, [false; 4], "a death not raised yet"),
        (0, 1, [false, true, false, false], "a raised death"),
        (1, 0, [false, false, false, true], "a sync death not raised yet"),
        (1, 1, [false, true, false, true], "a raised sync death"),
    ] {
        let e = &mut w.effects_mut(c).unwrap()[0];
        e.script.set(crate::game::effects::death::DEATH_ROW, row);
        e.engine.set(crate::game::effects::death::DEATH_RAISED_MARK, raised);
        assert_eq!(flags(&w), written, "{case}");
    }
    // A command begun: its record takes the shown effect's type in int 0, whatever the command's own int 0
    // (`Commands::ExecuteEffectStart` 0x00742B70, `SetInteger(0, 0)` at 0x00742BE4).
    let mut w = World::default();
    let c = idle(&mut w);
    w.effects_mut(c).unwrap().push(ranked(1, 250, 997));
    w.add_command(
        c,
        CommandData {
            ints: vec![5],
            ..command(EXECUTE_EFFECT)
        },
    );
    w.start_next(c, &crate::game::NoTables);
    let subs = executing_effect_subactions(&w, c).expect("a 32 under way");
    assert_eq!(subs.len(), 1);
    assert_eq!(subs[0].kind, SUBACTION_EXECUTE_EFFECT);
    assert_eq!(
        subs[0].data.ints().first(),
        Some(&FEIGN_DEATH),
        "the shown effect's type"
    );
}

/// `EFFECT_TYPE_SIMULATE_DEATH` (1045) and `EFFECT_TYPE_FEIGN_DEATH` (1041) are shown as effect poses (not excluded
/// like true `EFFECT_TYPE_DEATH` 7); a spawn-dead `SIMULATE_DEATH` (`SPAWNED_DEAD_MARK = 1`) starts directly in
/// `DEAD` (3) so corpses lie flat on area entry instead of falling from standing.
#[test]
fn simulate_death_and_feign_death_show_as_poses_while_true_death_does_not() {
    use crate::game::effects::animation::top_effect;
    use crate::game::effects::death::{DEAD, SPAWNED_DEAD_MARK, TYPE_SIMULATE_DEATH, is_spawned_dead};

    let mut w = World::default();
    let c = drawn(&mut w, "skeleton");

    // True death (type 7) stays excluded from top_effect (handled by `die`).
    w.effects_mut(c).unwrap().push(EffectData {
        kind: TYPE_DEATH,
        animation: 250,
        priority: 999,
        duration_type: DURATION_DEATH,
        ..Default::default()
    });
    assert!(
        top_effect(&w, c).is_none(),
        "true death is handled by die, not effect_poses"
    );
    assert!(!is_spawned_dead(&w, c));

    // Spawn-dead SIMULATE_DEATH (CREATURE_SPAWN_DEAD = 2) shows as top_effect and starts straight in DEAD (3).
    w.effects_mut(c).unwrap().clear();
    let mut spawn_dead = EffectData {
        kind: TYPE_SIMULATE_DEATH,
        animation: 250,
        priority: 997,
        duration_type: DURATION_PERMANENT,
        ..Default::default()
    };
    spawn_dead.engine.set(SPAWNED_DEAD_MARK, 1);
    w.effects_mut(c).unwrap().push(spawn_dead);
    assert!(is_spawned_dead(&w, c));
    assert_eq!(
        top_effect(&w, c).map(|(kind, row, ..)| (kind, row)),
        Some((TYPE_SIMULATE_DEATH, 250))
    );
    assert_eq!(
        effect_start_row(&w, c, &Tables::NONE, PAUSE_ROW),
        Some(DEAD),
        "spawned-dead corpse starts lying in DEAD (3)"
    );

    let states = TableRows::default()
        .int(ANY, "State", PAUSE_ROW, 0)
        .int(ANY, "State", 250, 1)
        .int(ANY, "State", DEAD, 1)
        .int(ANY, "TransitionTo", 250, DEAD)
        .int(ANY, "Type", DEAD, 1);

    // Non-spawn SIMULATE_DEATH and FEIGN_DEATH start with their animation (250 Die) to fall down first.
    w.effects_mut(c).unwrap().clear();
    w.effects_mut(c).unwrap().push(EffectData {
        kind: FEIGN_DEATH,
        animation: 250,
        priority: 997,
        duration_type: DURATION_TEMPORARY,
        ..Default::default()
    });
    assert!(!is_spawned_dead(&w, c));
    assert_eq!(
        top_effect(&w, c).map(|(kind, row, ..)| (kind, row)),
        Some((FEIGN_DEATH, 250))
    );
    assert_eq!(effect_start_row(&w, c, &states, PAUSE_ROW), Some(250));
}
