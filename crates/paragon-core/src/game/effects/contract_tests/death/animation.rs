use super::*;
use crate::game::effects::animation::executing_effect;
use crate::game::effects::death::{DEAD, DeathPlay, death_step, execute_effect_holds_dead};

/// The appearance whose death plays at blend -3.0 (`cmp ax, 0x4E29` at 0x007AB1FA).
const SHORT_BLEND_APPEARANCE: i32 = 0x4E29;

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
    answer: Option<(i32, DeathPlay, i32)>,
}

/// On its first tick, the death sub-action shall choose the row and how to play it. It uses Loop for a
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
        Step { case: "a standing creature plays its row once", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: 0, flags: 0, current: 1, answer: Some((250, Once, 0)) },
        Step { case: "the short-blend appearance plays it short", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: SHORT_BLEND_APPEARANCE, flags: 0, current: 1, answer: Some((250, OnceShort, 0)) },
        Step { case: "a creature already in the row's state goes to its loop", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: 0, flags: 0, current: 3, answer: Some((3, Loop, 0)) },
        Step { case: "a sync death plays placed", animation: 250, sync: SYNC, flag: NO_FLAG, appearance: 0, flags: 0, current: 1, answer: Some((250, Sync, 0)) },
        Step { case: "flag 0 plays no row, the state not skipped", animation: 250, sync: UNSYNC, flag: FLAG, appearance: 0, flags: 0, current: 3, answer: Some((250, Held, 0)) },
        Step { case: "a looping row comes before flag 0", animation: 20, sync: UNSYNC, flag: FLAG, appearance: 0, flags: 0, current: 1, answer: Some((20, Loop, 0)) },
        Step { case: "effects disabling movement over a lying row show Dead", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: 0, flags: 1, current: 10, answer: Some((DEAD, Loop, 0)) },
        Step { case: "disabling effects over a standing row change nothing", animation: 250, sync: UNSYNC, flag: NO_FLAG, appearance: 0, flags: 1, current: 1, answer: Some((250, Once, 0)) },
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
    use crate::animation::playing::PlayingRows;

    let mut w = World::default();
    let c = drawn(&mut w, "");
    w.effects_mut(c).unwrap().push(first_tick_death(250, false, true, 0));
    let body = w.entity_of(c).unwrap();
    w.ecs_mut().entity_mut(body).insert(PlayingRows::default());
    assert_eq!(death_step(&mut w, &STEP_ROWS, c, 3), Some((250, DeathPlay::Held, 0)));
    // The host's queued movement stop can enter idle before checking the death pose.
    w.part_mut::<PlayingRows>(c).unwrap().play(1, None);
    assert!(!crate::game::effects::death::needs_death_pose(&w, c));
    let mut rows = PlayingRows::default();
    rows.play(1, None);
    w.ecs_mut().entity_mut(body).insert(rows);
    assert!(crate::game::effects::death::needs_death_pose(&w, c));
    assert_eq!(
        death_step(&mut w, &STEP_ROWS, c, 1),
        Some((250, DeathPlay::Once, 0)),
        "the flag cleared"
    );
}

/// When a death's first tick plays its row, the death sub-action shall play it through the creature's Play at once,
/// at the play's blend: Once at 2.5, OnceShort at the code -3.0, a loop at the code -2.0, a sync death placed at 3.0,
/// Held plays nothing. The first tick returns the clip length. [ExecuteEffect 0x007AAC10: Play(anim, 1.0, 2.5, 0)
/// and -3.0 for 0x4E29 (Game/CSSubActionHandler.cpp:4038-4042), Play(anim, 1.0, -2.0, 1) (:4074),
/// PlayEffectOneShotPlaced 0x007A7290 (:4025); durationMs = elapsedMs + AnimationStepLength (:4029-4030)]
#[test]
fn clip_sites_a_deaths_first_tick_plays_through_the_creatures_play() {
    use crate::animation::play::Played;
    for (case, animation, sync, flag, appearance, current, blend) in [
        ("once", 250, false, false, 0, 1, Some(2.5)),
        (
            "short",
            250,
            false,
            false,
            SHORT_BLEND_APPEARANCE,
            1,
            Some(f32::INFINITY),
        ),
        ("loop", 250, false, false, 0, 3, Some(f32::INFINITY)),
        ("sync", 250, true, false, 0, 1, Some(3.0)),
        ("held", 250, false, true, 0, 3, None),
    ] {
        let mut w = World::default();
        let c = drawn(&mut w, "");
        w.model_state_mut(c).unwrap().appearance = appearance;
        w.effects_mut(c)
            .unwrap()
            .push(first_tick_death(animation, sync, flag, 0));
        let (row, _, ms) = death_step(&mut w, &STEP_ROWS, c, current).unwrap();
        let told: Vec<_> = w.told_iter::<Played>().map(|p| (p.row, p.blend)).collect();
        assert_eq!(told, blend.map(|b| (row, b)).into_iter().collect::<Vec<_>>(), "{case}");
        // The rows have no clips here, so the step is 0 ms.
        assert_eq!(ms, 0, "{case}");
    }
}

/// A living creature with its own death applied, on top, and its ExecuteEffect (32) under way, shown.
fn dying_shown() -> (World, u32) {
    let (mut w, c) = spawned(0);
    own_death(&mut w, c);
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
        let (w, c) = make();
        assert_eq!(execute_effect_holds_dead(&w, &HOLD_ROWS, c, playing), holds, "{case}");
    }
}

/// When a creature lying dead is raised again, sub-action 51 shall play its way out of Dead: Dead's TransitionTo, once
/// on the ground under it at blend 3.0, through the creature's Play, not the pause at once.
/// [ExecuteEffect 0x007AAC10: Game/CSSubActionHandler.cpp:4111-4152; PlayClipOnce 0x007A5E80; PlayClipTimed 0x007A4D50]
#[test]
fn clip_sites_a_raised_creatures_way_out_is_deads_transition() {
    use crate::animation::play::Played;
    const RISE: i32 = 263;
    const ROWS: Tables = Tables {
        ints: &[(0, "Type", 3, 1), (0, "TransitionTo", 3, RISE)],
        ..Tables::NONE
    };
    let mut w = World::default();
    let c = drawn(&mut w, "");
    let mut rows = crate::animation::playing::PlayingRows::default();
    rows.play(DEAD, None);
    let body = w.entity_of(c).unwrap();
    w.ecs_mut().entity_mut(body).insert(rows);
    let mut step = crate::game::commands::Subaction::default();
    step.data.set_int(0, crate::game::effects::TYPE_DEATH);
    assert!(crate::game::effects::animation::effect_exit_step(
        &mut w, &ROWS, c, &mut step
    ));
    let told: Vec<_> = w.told_iter::<Played>().map(|p| (p.row, p.blend)).collect();
    assert_eq!((step.length_ms, told), (0, vec![(RISE, 3.0)]));
}
