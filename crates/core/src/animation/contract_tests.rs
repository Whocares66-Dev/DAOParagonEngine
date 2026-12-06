//! The animation base's contract, asked at the area's boundary: what a script, a player or a save sees of what a body
//! plays. One test a property of the page's part 5 (properties 1 to 4, 7 and 9, and the body overlay's weight), each
//! naming the exe functions it stands on. The controllers' properties (5, 6, 8, 10: the movement animation, root
//! motion, the look-at, the sync tie) are their own page's.
//!
//! Exact properties (a row, a state, an order, a count) are compared exactly; weights and speeds, continuous values,
//! to a tolerance.

use crate::animation::clip_end::{AnimationDone, EndedClip, clip_done};
use crate::animation::clip_set::{Sampling, WeightTween};
use crate::animation::play::{Animation, Played, play};
use crate::animation::playing::{MOVEMENT_TREE, PAUSE, PlayingRows};
use crate::animation::trees::{APPLY, AppearanceTrees, Playing, REMOVE, TreeSet};
use crate::math::Vec3;
use crate::test_support::{Tables, creature, world};

/// Rows of the Animations table the tests play: a loop, a one-shot that hands to it, a look row (its `Type` bit 1),
/// a row the creature lacks whose `Replacement` it has, and a row the creature lacks with no replacement.
const LOOP: i32 = 600;
const ATTACK: i32 = 601;
const LOOK: i32 = 602;
const MISSING: i32 = 603;
const STAND_IN: i32 = 604;
const ABSENT: i32 = 605;
const ROWS: Tables = Tables {
    ints: &[
        (crate::tables::anim_base::ID, "Type", LOOP, 1),
        (crate::tables::anim_base::ID, "TransitionTo", ATTACK, LOOP),
        (crate::tables::anim_base::ID, "Type", LOOK, 2),
        (crate::tables::anim_base::ID, "Replacement", MISSING, STAND_IN),
    ],
    ..Tables::NONE
};

/// The rows the test creature has a clip for.
fn has(row: i32) -> bool {
    matches!(row, PAUSE | LOOP | ATTACK | LOOK | STAND_IN)
}

/// A play on the test creature at speed 1 and `blend`, every row's step a second long.
fn play_on(w: &mut crate::world::World, c: u32, row: i32, blend: f32) -> Option<Played> {
    let animation = Animation {
        base: true,
        has: &has,
        step_ms: &|_| 1000,
    };
    play(w, &ROWS, c, row, 1.0, blend, &animation)
}

/// Property 1 (`GetPlayingAnimation` 0x006956B0, `AnimBase::SetCurrentAnimation` 0x00A5FCC0, `WeightTween::SetLinear`
/// 0x00815130, `CCObject::Play` 0x0069B3D0, `Animation::BlendLength` 0x00694FE0): a play makes its row the playing one
/// at once and the one before it the previous; its clip's weight rises at `blend` a second (2.5: in 0.4 s) and the
/// previous clip's falls at the same; -1.0 is at once; the code -2.0 fades over a fifth of the row's step (a 1 s step:
/// 0.2 s, the blend 5.0). A loop asked again is still the row played: the previous row is that row too. Exact: the rows
/// and the blend code's rate. Tolerance: the weights.
#[test]
fn a_play_makes_its_row_the_playing_one_at_once_and_blends_at_its_rate() {
    let mut rows = PlayingRows::default();
    rows.play(LOOP, Some(&ROWS), None);
    rows.play(ATTACK, Some(&ROWS), None);
    assert_eq!((rows.current(), rows.previous()), (ATTACK, LOOP));
    rows.play(LOOP, Some(&ROWS), None);
    rows.play(LOOP, Some(&ROWS), None);
    assert_eq!((rows.current(), rows.previous()), (LOOP, LOOP));

    let (mut rising, mut falling) = (WeightTween::at(0.0), WeightTween::at(1.0));
    rising.set_weight(1.0, 2.5);
    falling.set_weight(0.0, 2.5);
    let (up, down) = (rising.update(0.2), falling.update(0.2));
    assert!((up - 0.5).abs() < 1e-5 && (down - 0.5).abs() < 1e-5, "{up} {down}");
    let (up, down) = (rising.update(0.2), falling.update(0.2));
    assert!((up - 1.0).abs() < 1e-5 && down.abs() < 1e-5, "{up} {down}");
    let mut at_once = WeightTween::at(0.0);
    at_once.set_weight(1.0, -1.0);
    assert_eq!(at_once.weight(), 1.0);

    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let played = play_on(&mut w, c, ATTACK, -2.0).expect("played");
    assert!((played.blend - 5.0).abs() < 1e-5, "{}", played.blend);
}

/// Property 2 (`CCObject::OnAnimEventAnimationDone` 0x00696C50, `SetNextAnimationIfNotLooping` 0x00A5F480,
/// `FadeOutFinishedAnimation` 0x00694E90): a one-shot that is still the row playing hands on at its end to its next row,
/// its `TransitionTo`, and its root motion's targets are let go; the end of a row no longer playing does nothing; a clip
/// played over the body fades out instead. Exact.
#[test]
fn a_one_shot_still_playing_hands_on_to_its_next_row_at_its_end() {
    let mut rows = PlayingRows::default();
    rows.play(ATTACK, Some(&ROWS), None);
    assert_eq!(rows.next(), LOOP, "the attack's TransitionTo");

    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let attack = EndedClip {
        row: ATTACK,
        looping: false,
        sampling: Sampling::Normal,
    };
    w.creature_data_mut(c).root_motion.run_without_clip();
    assert_eq!(
        clip_done(&mut crate::scripting::delivery::functions(&mut w).game, c, attack, LOOP),
        AnimationDone::Handled,
        "no longer playing"
    );
    assert!(w.creature_data(c).root_motion.is_lunging());
    let done = clip_done(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        attack,
        rows.current(),
    );
    assert_eq!(done, AnimationDone::PlayNext);
    assert!(done.clears_root_motion() && !w.creature_data(c).root_motion.is_lunging());
    let flinch = EndedClip {
        sampling: Sampling::Override,
        ..attack
    };
    assert_eq!(
        clip_done(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            flinch,
            ATTACK
        ),
        AnimationDone::FadeOut
    );
}

/// Property 3 (`CCObject::Play` 0x0069B3D0, `CCObject::UpdateMovement` 0x00697C90): a row the creature lacks plays its
/// `Replacement` if the creature has that, one hop, else nothing; a look row is queued as a request and plays nothing on
/// the body; the pause's speed is the asked speed plus `(rand() % 90) / 100 - 0.45`, one draw of the C runtime's stream.
/// Exact: the rows, the queue, the draw. Tolerance: the speed.
#[test]
fn a_play_falls_back_to_the_replacement_queues_a_look_row_and_varies_the_pause() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(play_on(&mut w, c, MISSING, 3.0).map(|p| p.row), Some(STAND_IN));
    assert_eq!(play_on(&mut w, c, ABSENT, 3.0), None);

    assert_eq!(play_on(&mut w, c, LOOK, 3.0), None, "nothing played on the body");
    assert_eq!(w.animation_requests(c).map(|r| r.once.len()), Some(1));

    let mut stream = *w.random();
    let expected = 1.0 + ((f64::from(stream.crt_rand() % 90) / 100.0) - 0.45) as f32;
    let pause = play_on(&mut w, c, PAUSE, 3.0).expect("played");
    assert!((pause.speed - expected).abs() < 1e-6, "{} {expected}", pause.speed);
    assert_eq!(*w.random(), stream, "one draw");
}

/// Property 4 (`AnimBase::FindNodeByAnimationId` 0x00A5E500, `CCCreature::SetCombatTrees` 0x006A7F30,
/// `CCCreature::ApplyAnimationTree` 0x006B5B30): a row plays the clip of the first tree in the creature's order that has
/// it; with the combat trees on the combat tree is searched before the explore tree, off the reverse; removing the tree
/// the playing row's clip comes from plays it again: the row itself if it loops, else the pause. Exact.
#[test]
fn a_row_plays_from_the_first_tree_that_has_it_and_a_removed_tree_replays_the_row() {
    let trees = AppearanceTrees {
        model: "explore".into(),
        combat_model: "combat".into(),
        ..AppearanceTrees::default()
    };
    let mut set = TreeSet::for_appearance(&trees, false, &|_| false);
    let both = |tree: &str, row: i32| (row == ATTACK).then(|| tree.to_owned());
    assert_eq!(set.find_node_by_animation_id(ATTACK, both).as_deref(), Some("explore"));
    set.set_combat_trees(true, &trees, &[]);
    assert_eq!(set.find_node_by_animation_id(ATTACK, both).as_deref(), Some("combat"));
    set.set_combat_trees(false, &trees, &[]);
    assert_eq!(set.find_node_by_animation_id(ATTACK, both).as_deref(), Some("explore"));

    set.apply(APPLY, "lent", None);
    let from_lent = |tree: &str, row: i32| tree == "lent" && row == LOOP;
    let replay = |set: &mut TreeSet, loops: bool| {
        set.apply(
            REMOVE,
            "lent",
            Some(Playing {
                row: LOOP,
                loops,
                has: &from_lent,
            }),
        )
    };
    assert_eq!(replay(&mut set.clone(), true), Some(LOOP));
    assert_eq!(replay(&mut set, false), Some(PAUSE));
    assert_eq!(set.index_of("lent"), None);
}

/// Property 7 (`ClientAIMaster::Update` 0x0064A2D0, `CCObject::DispatchAnimationEvents` 0x0069A600,
/// `CCCreature::OnAnimationEvent` 0x006C0BF0, `CCObject::OnAnimationEvent` 0x00694EE0): a clip's event is heard a frame
/// after it was raised, once, through the creature's reader of its kind, then the movement's animation, then the reader
/// every object has, which hands a BlendStart to the body whose clip it is. Exact: the order.
#[test]
fn a_clip_event_is_heard_a_frame_late_by_its_reader_the_movement_then_every_objects_reader() {
    use crate::game::commands::contract_tests::{FRAME_MS, Stage};
    const HIDE_NODE: u32 = 39;
    const BLEND_START: u32 = 11;
    let mut s = Stage::new();
    let c = s.creature(Vec3::ZERO);
    s.show(c);
    s.raise(c, HIDE_NODE, "hood");
    s.raise(c, BLEND_START, "");
    assert!(s.heard.order.is_empty(), "raised, not yet heard");
    s.frame(FRAME_MS);
    assert_eq!(s.heard.order, ["node", "movement", "movement", "blend start"]);
    assert_eq!(s.heard.blend_starts, [(c, String::new())]);
    s.frame(FRAME_MS);
    assert_eq!(s.heard.order.len(), 4, "heard once");
}

/// Property 9 (`CCCreature::UpdateIdleTwitch` 0x006AB6E0, `ResetTwitchCountdown` 0x006A59D0,
/// `PickPauseTwitchAnimation` 0x006A01E0): a creature standing in its pause out of combat with no command, the party
/// beside it, whose countdown has run out queues a PlayAnimation of row 640 + rand() % 5 with loops -1, a 400 ms lead,
/// played next and interruptible (the exe's ints 2 and 5 and flags 4 and 7), turns its look-at back to neutral and rolls a new countdown of its row's wait plus up to half of
/// it again; standing in any other row, the countdown waits. Exact.
#[test]
fn an_idle_creature_twitches_when_its_countdown_runs_out() {
    use crate::animation::idle_twitch::{Frame, Party, TWITCH_FIRST, base_ms, update};
    use crate::game::commands::PLAY_ANIMATION;
    use crate::game::commands::queue::PLAY_INTERRUPTIBLE_FLAG;
    // The PlayAnimation command's ints as Paragon's queue holds them: [row, loops, play next, blend in, next, lead].
    const LOOPS_INT: usize = 1;
    const PLAY_NEXT_INT: usize = 2;
    const LEAD_INT: usize = 5;
    // globals.gda's idle waits, rows 12 to 15 of its Value column, as shipped.
    let waits = [(12, 12_000.0), (13, 6_000.0), (14, 10_000.0), (15, 5_000.0)]
        .into_iter()
        .fold(crate::test_support::TableRows::default(), |t, (row, ms)| {
            t.float_hashed(crate::TABLE_GLOBAL, 0x3FC1_3DE1, row, ms)
        });
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let mode = crate::gui::GameMode::Explore;
    let party = Party {
        controlled: w.hero(),
        mode,
    };
    let wait = base_ms(
        &waits,
        mode,
        false,
        crate::game::combat::hostile_to(&w, c, party.controlled),
    );
    let standing = |playing| Frame {
        elapsed_ms: 1,
        playing: Some(playing),
        combat_trees: false,
        command_ended: false,
    };
    w.insert_twitch_countdown(c, 0);
    update(&mut w, c, &party, &standing(LOOP), &waits);
    assert_eq!(
        w.twitch_countdown(c),
        Some(&crate::animation::idle_twitch::TwitchCountdown(0)),
        "busy: the countdown waits"
    );
    assert!(w.orders(c).unwrap().commands.is_empty());

    update(&mut w, c, &party, &standing(PAUSE), &waits);
    let o = w.orders(c).unwrap();
    let twitch = o.commands.iter().find(|q| q.kind == PLAY_ANIMATION).expect("queued");
    assert!(
        (TWITCH_FIRST..TWITCH_FIRST + 5).contains(&twitch.ints[0]),
        "{}",
        twitch.ints[0]
    );
    assert_eq!(
        (
            twitch.ints[LOOPS_INT],
            twitch.ints[PLAY_NEXT_INT],
            twitch.ints[LEAD_INT]
        ),
        (-1, 1, 400)
    );
    assert!(twitch.flags[PLAY_INTERRUPTIBLE_FLAG]);
    assert!(crate::test_support::look_at_switches(&w, c).contains(&false));
    let next = w.twitch_countdown(c).unwrap().0;
    assert!((wait..wait + wait / 2).contains(&next), "{next}");
}

/// The body overlay (`AnimWeightRequests::Apply` 0x007F4A50): its weight is the largest raise times every scale,
/// clamped to 0..=1. Tolerance.
#[test]
fn the_body_overlay_weighs_the_largest_raise_times_every_scale() {
    use crate::animation::body_overlay::{RequestKind, WeightRequests};
    let mut r = WeightRequests::default();
    r.set_request(0, RequestKind::Raise, 0.2, 0.0, false);
    r.set_request(1, RequestKind::Raise, 0.8, 0.0, false);
    r.set_request(2, RequestKind::Scale, 0.5, 0.0, false);
    assert!((r.combined() - 0.4).abs() < 1e-6, "{}", r.combined());
    r.set_request(3, RequestKind::Scale, 4.0, 0.0, false);
    assert_eq!(r.combined(), 1.0);
}

/// Before its first play a body is in the movement tree and its next row is the pause (`AnimBase::AnimBase`
/// 0x00A60B50): a statue made before any play plays the pause. Exact.
#[test]
fn a_body_before_its_first_play_is_in_the_movement_tree_and_hands_to_the_pause() {
    let rows = PlayingRows::default();
    assert_eq!((rows.current(), rows.next()), (MOVEMENT_TREE, PAUSE));
}
