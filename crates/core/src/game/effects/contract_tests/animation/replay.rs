//! Replaying the top animation after release or resume.

use super::*;
use crate::game::effects::suspend::EffectAnimationReplay;

/// The animation table's rows the first tick of a death reads: Die (250) and Dead (3) of one lying state, Dead looping,
/// Die going on to it; the pause (1) of none, and a row (10) of state 1.
const DEATH_STATES: Tables = Tables {
    ints: &[
        (0, "State", 250, 2),
        (0, "State", 3, 2),
        (0, "State", 10, 1),
        (0, "Type", 3, 1),
        (0, "TransitionTo", 250, 3),
    ],
    ..Tables::NONE
};

/// Looping animation rows for `ReplayEffectAnimation`: the Animations table's `Type` bit 0 (worksheet 0,
/// `AnimTypeHasFlag` 0x005CA610).
const LOOPS: Tables = Tables {
    ints: &[(0, "Type", 148, 1)],
    ..Tables::NONE
};

/// Animation rows for the replay: `Type` bit 0 marks a loop, `TransitionTo` links a row to the next; `tree` is what the
/// creature's own tree says of every clip, none where it has none.
struct ChainRows {
    tree: Option<bool>,
}

/// Fixture: a row that loops; one-shots two, five and six steps from their loop; one whose TransitionTo leads to row 0,
/// which the table marks looping; one with no TransitionTo and no loop.
const LOOPS_NOW: i32 = 700;

const TWO_STEPS: i32 = 710;

const FIVE_STEPS: i32 = 720;

const SIX_STEPS: i32 = 730;

const TO_ZERO: i32 = 740;

const DEAD_END: i32 = 750;

impl Data for ChainRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != crate::tables::anim_base::ID {
            return None;
        }
        match (column, row) {
            ("Type", LOOPS_NOW | 712 | 725 | 736 | 0) => Some(1),
            ("Type", _) => Some(0),
            ("TransitionTo", 710 | 711) => Some(row + 1),
            ("TransitionTo", 720..=724) => Some(row + 1),
            ("TransitionTo", 730..=735) => Some(row + 1),
            ("TransitionTo", TO_ZERO) => Some(0),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == crate::tables::anim_base::ID && column == "AnimName").then(|| format!("anim{row}"))
    }
    fn clip_loops(&self, _: &crate::animation::trees::TreeSet, _: i32) -> crate::animation::ClipNodeLoops {
        self.tree.map(Some)
    }
}

/// What the replay plays on a creature listing `effects`, with `data`.
fn replay(effects: Vec<EffectData>, data: &dyn Data, play_pause: bool) -> Option<i32> {
    let (mut w, c) = listing(effects);
    rule(&mut w, Some(data), |f| {
        crate::game::effects::animation::replay_effect_animation(f.game.world, f.game.tables, c, play_pause)
    })
    .0
}

/// One case of a replay: the effects listed, what the tree says of every clip, and the row played.
struct ReplayCase {
    case: &'static str,
    effects: Vec<EffectData>,
    tree: Option<bool>,
    played: Option<i32>,
}

/// When a conversation or a cut releases a creature, the execute-effect sub-action shall immediately have the host play
/// its top's animation followed along TransitionTo to a looping row within 5 steps, else nothing.
/// [CCObject::ReplayEffectAnimation 0x006964D0: 0x006964F2 to 0x00696512, `MOV EBX, 0x5`; GetTopEffectAnimation
/// 0x0079F240; IsAnimationLooping 0x00695390; the release 0x007F2B22]
#[test]
fn a_release_replays_the_top_animation_followed_to_its_loop() {
    #[rustfmt::skip]
    let cases = [
        ReplayCase { case: "a top that loops, as it is", effects: vec![ranked(1, LOOPS_NOW, 5)], tree: None, played: Some(LOOPS_NOW) },
        ReplayCase { case: "a one-shot two steps from its loop", effects: vec![ranked(1, TWO_STEPS, 5)], tree: None, played: Some(712) },
        ReplayCase { case: "five steps reach the loop", effects: vec![ranked(1, FIVE_STEPS, 5)], tree: None, played: Some(725) },
        ReplayCase { case: "six steps do not: nothing", effects: vec![ranked(1, SIX_STEPS, 5)], tree: None, played: None },
        ReplayCase { case: "a chain to row 0: nothing", effects: vec![ranked(1, TO_ZERO, 5)], tree: None, played: None },
        ReplayCase { case: "a chain ending on no loop: nothing", effects: vec![ranked(1, DEAD_END, 5)], tree: None, played: None },
        ReplayCase { case: "the top's, not the latest's", effects: vec![ranked(1, LOOPS_NOW, 9), ranked(2, TWO_STEPS, 1)], tree: None, played: Some(LOOPS_NOW) },
        ReplayCase { case: "the tree says the first row loops", effects: vec![ranked(1, TWO_STEPS, 5)], tree: Some(true), played: Some(TWO_STEPS) },
        ReplayCase { case: "the tree says no row loops", effects: vec![ranked(1, LOOPS_NOW, 5)], tree: Some(false), played: None },
    ];
    for ReplayCase {
        case,
        effects,
        tree,
        played,
    } in cases
    {
        assert_eq!(replay(effects, &ChainRows { tree }, false), played, "{case}");
    }
    // A paralysis on top has its stored animation replayed, not the 0 sub-action 51 shows for one.
    let paralysis = EffectData {
        kind: TYPE_PARALYZE,
        ..ranked(1, LOOP_ROW, PARALYZE_PRIORITY)
    };
    assert_eq!(
        replay(vec![paralysis], &ANIM_ROWS, false),
        Some(LOOP_ROW),
        "a paralysis' stored animation"
    );
    // A death's Die goes on to Dead, the loop.
    let death = EffectData {
        kind: TYPE_DEATH,
        duration_type: DURATION_DEATH,
        animation: 250,
        ..Default::default()
    };
    assert_eq!(replay(vec![death], &DEATH_STATES, false), Some(3), "Die on to Dead");
}

/// If a released creature has no top effect animation, then the execute-effect sub-action shall immediately have the
/// host play the pause only when the release asks for it, and nothing otherwise. [ReplayEffectAnimation 0x006964D0:
/// 0x00696551, 0x00696558 to 0x0069657E; GetTopEffectAnimation 0x0079F240 answering 0 at 0x0079F24C and 0x0079F257]
#[test]
fn with_no_top_animation_a_release_plays_the_pause_only_when_asked() {
    struct Case {
        case: &'static str,
        effects: Vec<EffectData>,
        asked: bool,
        played: Option<i32>,
    }
    #[rustfmt::skip]
    let cases: [Case; 6] = [
        Case { case: "no effect, not asked", effects: vec![], asked: false, played: None },
        Case { case: "no effect, asked", effects: vec![], asked: true, played: Some(PAUSE_ROW) },
        Case { case: "an effect that does not rank, not asked", effects: vec![ranked(1, LOOP_ROW, 0)], asked: false, played: None },
        Case { case: "an effect that does not rank, asked", effects: vec![ranked(1, LOOP_ROW, 0)], asked: true, played: Some(PAUSE_ROW) },
        Case { case: "a top whose chain ends on no loop, asked", effects: vec![ranked(1, DEAD_END, 5)], asked: true, played: None },
        Case { case: "a top whose chain reaches row 0, asked", effects: vec![ranked(1, TO_ZERO, 5)], asked: true, played: None },
    ];
    for Case {
        case,
        effects,
        asked,
        played,
    } in cases
    {
        assert_eq!(replay(effects, &ChainRows { tree: None }, asked), played, "{case}");
    }
    assert_eq!(
        replay(vec![], &DEATH_STATES, true),
        Some(PAUSE_ROW),
        "the death's rows, asked"
    );
}

/// A creature listing the knockdown permanent, ranked and animated where asked, its resume run with the
/// looping row 148: the world after.
fn resumed(animated_top: bool, invalid: bool, queued: bool) -> (World, u32) {
    let mut w = World::default();
    let c = drawn(&mut w, "");
    let mut knock = held(KNOCKDOWN, DURATION_PERMANENT, 0, c, FIRST_ID);
    if animated_top {
        knock.animation = 148;
        knock.priority = 981;
    }
    knock.invalid = invalid;
    *w.effects_mut(c).unwrap() = vec![knock].into();
    if queued {
        w.orders_mut(c).unwrap().commands.push_back(execute_effect_command());
    }
    resume(&mut w, Some(&LOOPS), c);
    (w, c)
}

/// When an object's effects are resumed, the execute-effect sub-action shall immediately hand the host its top effect's
/// animation followed to its loop, and nothing, not the pause, without one. [CCObject::ResumeEffects 0x006978F0:
/// ReplayEffectAnimation(0) at 0x00697904, `PUSH 0x0` at 0x00697900]
#[test]
fn a_resume_replays_the_top_animation_without_the_pause() {
    let (w, c) = resumed(true, false, false);
    assert_eq!(
        w.told::<EffectAnimationReplay>(),
        [EffectAnimationReplay { object: c, row: 148 }],
        "a top with a looping animation"
    );
    let (w, _) = resumed(false, false, false);
    assert!(
        w.told::<EffectAnimationReplay>().is_empty(),
        "no top animation: not the pause"
    );
    let mut w = World::default();
    let bare = drawn(&mut w, "");
    resume(&mut w, Some(&LOOPS), bare);
    assert!(w.told::<EffectAnimationReplay>().is_empty(), "no effect at all");
    assert_eq!(execute_effects(&w, bare), 0, "no effect at all: no command");
}

/// When an object's effects are resumed, the execute-effect sub-action shall queue its top's execute-effect command
/// after the apply's own, whether the top is valid or not and without looking for one queued. [ResumeEffects
/// 0x006978F0: the apply at 0x006978FE, then 0x0069790F to 0x0069791F]
#[test]
fn a_resume_queues_the_tops_execute_effect_after_the_apply_without_looking() {
    struct Case {
        case: &'static str,
        invalid: bool,
        queued: bool,
        count: usize,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a valid top: the apply's and the tail's", invalid: false, queued: false, count: 2 },
        Case { case: "an invalid top, one queued: the tail's beside it", invalid: true, queued: true, count: 2 },
    ];
    for Case {
        case,
        invalid,
        queued,
        count,
    } in cases
    {
        let (w, c) = resumed(true, invalid, queued);
        assert_eq!(execute_effects(&w, c), count, "{case}");
    }
}
