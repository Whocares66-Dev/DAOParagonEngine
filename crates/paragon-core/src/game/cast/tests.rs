//! Tests of cast timing, impacts, sub-action progress, action-bar floaties, and projectile destinations.

use super::*;
use crate::game::commands::{
    SUBACTION_ANIMATION as ANIMATION, SUBACTION_CAST as CAST, SUBACTION_CONJURE as CONJURE,
    SUBACTION_PENDING as PENDING,
};
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// AnimationStepLength (0x006957A0) over the arcane horror's casts, its nodes' lengths from its files: Cast Direct
/// (246, 1300 ms) runs on into Cast Direct end (290, 767 ms), Cast Area (247, 2267 ms) into Cast Area end (291),
/// which it lacks (-1000 ms), both to the pause (1, a loop). Four fifths of each are sub-action 37's 1654 ms and
/// 1014 ms, as vanilla's horror's Spirit Blasts last 1.69 to 1.79 s and its area casts 1.05 to 1.15 s (#213).
#[test]
fn a_missing_node_counts_minus_a_second() {
    let node = |r: i32| match r {
        246 => 1300,
        290 => 767,
        247 => 2267,
        291 => MISSING_NODE_MS,
        1 => 1267,
        _ => 0,
    };
    let looping = |r: i32| r == 1;
    let next = |r: i32| match r {
        246 => 290,
        247 => 291,
        290 | 291 => 1,
        _ => 0,
    };
    let step = |row: i32, node: &dyn Fn(i32) -> i32, looping: &dyn Fn(i32) -> bool, next: &dyn Fn(i32) -> i32| {
        crate::animation::animation_step_length(
            &crate::animation::StepRows {
                length_ms: node,
                has_node: &|_| false,
                loops: looping,
                transition_to: next,
                event_ms: &|_, _| None,
                killer: None,
            },
            row,
        )
    };
    // PlayAnimation (0x007A4390) subtracts BlendLength from the whole chain.
    for (row, expected_ms, seconds) in [(246, 2067, 1.654), (247, 1267, 1.014)] {
        let ms = step(row, &node, &looping, &next);
        assert_eq!(ms, expected_ms, "row {row}");
        assert!((cast_command_seconds(ms) - seconds).abs() < 1e-6, "row {row}");
    }
    // A loop answers its own length; a chain stops after five nodes.
    assert_eq!(step(1, &node, &looping, &next), 1267);
    let endless = |r: i32| r + 1;
    assert_eq!(step(10, &|_| 100, &|_| false, &endless), 500);
}

/// The impacts fall due in their order, each once, however many frames pass between.
#[test]
fn a_casts_impacts_fall_due_once_each() {
    let mut impacts = Impacts::at([0.6, 1.23, 1.8, 2.43]);
    assert_eq!(impacts.due(0.5), 0);
    assert_eq!(impacts.due(0.6), 1);
    assert_eq!(impacts.due(0.7), 0);
    assert_eq!(impacts.due(2.0), 2);
    assert_eq!(impacts.due(9.0), 1);
    assert_eq!(impacts.due(10.0), 0);
}

/// An aimed ability goes Aim, its wait, Fire, Withdraw in that order, the impact at Fire's own launch event inside
/// Fire's clip, and ends after the Withdraw; a creature with no Fire clip has neither Fire nor Withdraw
/// (`plan_shot`'s steps for a talent, DAOLib dev/ABILITIES.md).
#[test]
fn an_aimed_ability_is_aim_wait_fire_withdraw_in_order() {
    use crate::game::swing::{ShotClips, ShotEvents, plan_shot};
    let clips = ShotClips {
        aim: Some(1.0),
        aim_loop: true,
        fire: Some(0.8),
        withdraw: Some(0.4),
    };
    let events = ShotEvents {
        aim_load: Some(0.3),
        fire_load: None,
        fire_launch: Some(0.6),
    };
    let plan = plan_shot(10.0, 0, 500, &clips, &events);
    assert_eq!(plan.wait, (11.0, 11.5));
    assert_eq!(plan.loop_at, Some(11.0));
    // QueueAimFireIfSeen (0x007A4DD0) queues Fire after the wait. Its launch event
    // is 600 ms into the 800 ms clip, followed by a 400 ms Withdraw.
    assert_eq!(plan.fire_at, Some(11.5));
    assert!(plan.launch_at.is_some_and(|at| (at - 12.1).abs() < 1e-5));
    assert!((plan.withdraw_at.unwrap() - 12.3).abs() < 1e-5);
    assert!((plan.until - 12.7).abs() < 1e-5);
    let no_fire = plan_shot(10.0, 0, 500, &ShotClips { fire: None, ..clips }, &events);
    assert_eq!((no_fire.fire_at, no_fire.withdraw_at), (None, None));
    assert!((no_fire.until - 11.5).abs() < 1e-5);
    // No wait, no loop clip to hold it.
    assert_eq!(plan_shot(10.0, 0, 0, &clips, &events).loop_at, None);
}

/// A cast's impacts fall where the clip puts them: each event 7 of a creature's own clip, else the one event of a
/// projectile's launch; a clip with no event raises none (0x007A7440, `OnAnimationEvent` 0x006C0BF0; #304: Assault's
/// four blows).
#[test]
fn a_casts_impacts_fall_at_the_clips_events() {
    let now = 20.0;
    let mut own = cast_impacts(Some(&[0.2, 0.6, 1.0]), false, [Some(0.2), None, None], now);
    assert_eq!(own.times(), [now + 0.2, now + 0.6, now + 1.0]);
    assert_eq!(own.due(now + 0.7), 2);
    // A projectile's launch (event 10) is the one impact, whatever the clip's own events.
    let flight = cast_impacts(Some(&[0.2, 0.6]), true, [Some(0.2), Some(0.4), Some(0.9)], now);
    assert_eq!(flight.times(), [now + 0.9]);
    // Nothing read: no impact.
    let unread = cast_impacts(None, false, [None; 3], now);
    assert_eq!(unread.times(), [] as [f32; 0]);
}

/// An ability whose projectile row is 0 makes no projectile at its load event: `OnAnimEventProjectileLoad`
/// (0x006B6F60) raises its impact there instead (0x006B731A..0x006B7323, `RaiseAbilityImpact(0)`). With a
/// projectile the impact is the launch's, and the load only makes it.
#[test]
fn an_ability_with_no_projectile_raises_its_impact_at_the_load_event() {
    let events = [Some(0.2), Some(0.5), Some(0.9)];
    assert_eq!(impact_event(false, events), Some(0.5));
    assert_eq!(impact_event(true, events), Some(0.9));
    // A projectile with no launch event is never launched, and one with no load has none to launch.
    assert_eq!(impact_event(true, [Some(0.2), Some(0.5), None]), None);
    assert_eq!(impact_event(true, [Some(0.2), None, Some(0.9)]), None);
    assert_eq!(impact_event(true, [None, Some(0.9), Some(0.5)]), None);
    // The load's impact beside the clip's event 7.
    let now = 20.0;
    let none = cast_impacts(None, false, events, now);
    assert_eq!(none.times(), [now + 0.2, now + 0.5]);
}

/// A progress record of the kind, value and held byte given.
fn bar(kind: u32, value: f32, held: bool) -> SubActionProgress {
    SubActionProgress { kind, value, held }
}

/// `CSSubActionHandler::Execute` (0x007A7300) before a step ([`SubActionProgress::begin`]): a step that has spent
/// time (+0xC non-zero, 0x007A7346) leaves the record; else a record of no kind (0x007A734C), empty or full
/// (0x00B190A4, 0x00ADDC94) is taken; so is a partway one by the conjure, the one kind of the list at +0x50
/// (0x007A7387); any other kind holds it (0x007A7390), its own kind's too, as the test is the list. Taking sets it
/// with `SetValue(0.0)` (0x007A73A0), which leaves the held byte (0x0069F8D0).
#[test]
fn execute_takes_or_holds_the_record_on_a_sub_actions_first_step() {
    // (case, the record found, the kind begun, its time spent, the record left)
    #[rustfmt::skip]
    let rows = [
        ("time spent: left", bar(CONJURE, 0.4, false), ANIMATION, 5, bar(CONJURE, 0.4, false)),
        ("a negative time spent: left", bar(ANIMATION, 1.0, true), CONJURE, -3, bar(ANIMATION, 1.0, true)),
        ("a zeroed record: left", SubActionProgress::default(), CONJURE, 1, SubActionProgress::default()),
        ("no kind: taken", bar(0, 0.5, false), ANIMATION, 0, bar(ANIMATION, 0.0, false)),
        ("empty: taken", bar(CONJURE, 0.0, false), ANIMATION, 0, bar(ANIMATION, 0.0, false)),
        ("full: taken", bar(CONJURE, 1.0, false), ANIMATION, 0, bar(ANIMATION, 0.0, false)),
        ("a conjure takes a partway one", bar(ANIMATION, 0.6, false), CONJURE, 0, bar(CONJURE, 0.0, false)),
        ("a conjure restarts its own", bar(CONJURE, 0.3, false), CONJURE, 0, bar(CONJURE, 0.0, false)),
        ("an animation holds a partway one", bar(CONJURE, 0.25, false), ANIMATION, 0, bar(CONJURE, 0.25, true)),
        ("the cast holds it", bar(CONJURE, 0.25, false), CAST, 0, bar(CONJURE, 0.25, true)),
        ("the pending step holds it", bar(CONJURE, 0.25, false), PENDING, 0, bar(CONJURE, 0.25, true)),
        ("its own kind's is held", bar(ANIMATION, 0.25, false), ANIMATION, 0, bar(ANIMATION, 0.25, true)),
        ("the cast holds an animation's", bar(ANIMATION, 0.25, false), CAST, 0, bar(ANIMATION, 0.25, true)),
        ("pending holds an animation's", bar(ANIMATION, 0.25, false), PENDING, 0, bar(ANIMATION, 0.25, true)),
        ("taking a held one keeps the byte", bar(CONJURE, 0.0, true), ANIMATION, 0, bar(ANIMATION, 0.0, true)),
        ("the conjure taking a held one keeps it", bar(ANIMATION, 0.5, true), CONJURE, 0, bar(CONJURE, 0.0, true)),
    ];
    for (case, found, kind, spent, left) in rows {
        let mut record = found;
        record.begin(kind, spent);
        assert_eq!(record, left, "{case}");
    }
    // A step that has spent time leaves the record alone, whatever it holds: each record, either kind, each time.
    let records = [
        SubActionProgress::default(),
        bar(CONJURE, 0.4, false),
        bar(ANIMATION, 1.0, true),
    ];
    for record in records {
        for kind in [CONJURE, ANIMATION] {
            for spent in [1, 5, -3] {
                let mut left = record;
                left.begin(kind, spent);
                assert_eq!(left, record, "{record:?} kind {kind} spent {spent}");
            }
        }
    }
}

/// `Execute` after a step ([`SubActionProgress::end`], `StoreProgress` 0x007A3130), for the conjure alone
/// (0x007A73CE): its own progress going on (0), time spent over its length (`SubAction::GetProgress` 0x00742160), 1
/// for no length or a negative one (0x00742171's JLE), unclamped until `SetValue` (0x0069F8D0) clamps it; full when
/// done (1); empty for any other answer. `SetValue` clears the held byte for any value but 0 and 1, and leaves the
/// bar's kind.
#[test]
fn execute_stores_a_conjures_progress_after_its_step() {
    // (case, the record found, the kind stored, spent ms, length ms, the answer, the record left)
    #[rustfmt::skip]
    let rows = [
        ("partway", bar(CONJURE, 0.5, true), CONJURE, 250, 1000, 0, bar(CONJURE, 0.25, false)),
        ("nothing spent: empty", bar(CONJURE, 0.5, true), CONJURE, 0, 1000, 0, bar(CONJURE, 0.0, true)),
        ("no length: whole", bar(CONJURE, 0.5, true), CONJURE, 300, 0, 0, bar(CONJURE, 1.0, true)),
        ("a length of -1: whole", bar(CONJURE, 0.5, true), CONJURE, 300, -1, 0, bar(CONJURE, 1.0, true)),
        ("a negative length: whole", bar(CONJURE, 0.5, true), CONJURE, 300, -1000, 0, bar(CONJURE, 1.0, true)),
        ("past its length: 1, cleared", bar(CONJURE, 0.5, true), CONJURE, 1500, 1000, 0, bar(CONJURE, 1.0, false)),
        ("exactly its length: 1 itself", bar(CONJURE, 0.5, true), CONJURE, 1000, 1000, 0, bar(CONJURE, 1.0, true)),
        ("done", bar(CONJURE, 0.3, true), CONJURE, 100, 1000, 1, bar(CONJURE, 1.0, true)),
        ("done with nothing spent", bar(CONJURE, 0.3, true), CONJURE, 0, 1000, 1, bar(CONJURE, 1.0, true)),
        ("done past its length", bar(CONJURE, 0.3, true), CONJURE, 5000, 1000, 1, bar(CONJURE, 1.0, true)),
        ("done with no length", bar(CONJURE, 0.3, true), CONJURE, 0, 0, 1, bar(CONJURE, 1.0, true)),
        ("failed", bar(CONJURE, 0.7, true), CONJURE, 700, 1000, -1, bar(CONJURE, 0.0, true)),
        ("an answer of 2 fails", bar(CONJURE, 0.7, true), CONJURE, 700, 1000, 2, bar(CONJURE, 0.0, true)),
        ("an answer of 3 fails", bar(CONJURE, 0.7, true), CONJURE, 700, 1000, 3, bar(CONJURE, 0.0, true)),
        ("the least int fails", bar(CONJURE, 0.7, true), CONJURE, 700, 1000, i32::MIN, bar(CONJURE, 0.0, true)),
        ("an answer of -7 fails", bar(CONJURE, 0.0, false), CONJURE, 400, 1000, -7, bar(CONJURE, 0.0, false)),
        ("its kind kept", bar(ANIMATION, 0.5, false), CONJURE, 200, 1000, 0, bar(ANIMATION, 0.2, false)),
        ("its kind kept, done", bar(ANIMATION, 0.5, false), CONJURE, 200, 1000, 1, bar(ANIMATION, 1.0, false)),
        ("its kind kept, failed", bar(ANIMATION, 0.5, false), CONJURE, 200, 1000, -1, bar(ANIMATION, 0.0, false)),
        ("an animation's: nothing", bar(CONJURE, 0.25, true), ANIMATION, 500, 1000, 0, bar(CONJURE, 0.25, true)),
        ("an animation done: nothing", bar(CONJURE, 0.25, true), ANIMATION, 500, 1000, 1, bar(CONJURE, 0.25, true)),
        ("an animation failed", bar(CONJURE, 0.25, true), ANIMATION, 500, 1000, -1, bar(CONJURE, 0.25, true)),
        ("a cast going on stores nothing", bar(CONJURE, 0.25, true), CAST, 500, 1000, 0, bar(CONJURE, 0.25, true)),
        ("a cast stores nothing", bar(CONJURE, 0.25, true), CAST, 500, 1000, 1, bar(CONJURE, 0.25, true)),
        ("a failed cast stores nothing", bar(CONJURE, 0.25, true), CAST, 500, 1000, -1, bar(CONJURE, 0.25, true)),
        ("pending's going on: nothing", bar(CONJURE, 0.25, true), PENDING, 500, 1000, 0, bar(CONJURE, 0.25, true)),
        ("pending's done: nothing", bar(CONJURE, 0.25, true), PENDING, 500, 1000, 1, bar(CONJURE, 0.25, true)),
        ("pending's: nothing", bar(CONJURE, 0.25, true), PENDING, 500, 1000, -1, bar(CONJURE, 0.25, true)),
    ];
    for (case, found, kind, spent, length, result, left) in rows {
        let mut record = found;
        record.end(kind, spent, length, result);
        assert_eq!(record, left, "{case}");
    }
}

/// A conjure's bar fills with its time and ends full on success, empty on failure; another sub-action does not take
/// a bar that is partway (0x007A7300, 0x007A3130). One record through each step in turn.
#[test]
fn a_conjures_bar_follows_its_step_and_a_partway_bar_is_not_taken() {
    let mut bar = SubActionProgress::default();
    bar.begin(CONJURE, 0);
    bar.end(CONJURE, 500, 1000, 0);
    assert_eq!(bar.value, 0.5);
    bar.begin(ANIMATION, 0);
    assert!(
        bar.held && bar.kind == CONJURE,
        "an animation does not take a partway bar"
    );
    bar.end(CONJURE, 1000, 1000, 1);
    assert_eq!(bar.value, 1.0);
    bar.end(CONJURE, 0, 1000, -1);
    assert_eq!(bar.value, 0.0);
}

/// Once made, the record is the one every later use reads (0x006AB46B: +0xB64 set, no new one): what a step left on
/// it, kind, value and held byte, stays from one sub-action to the next.
#[test]
fn a_creatures_progress_record_persists_between_uses() {
    let (mut w, c, _) = two_creatures();
    sub_action_begin(&mut w, c, CONJURE, 0);
    sub_action_end(&mut w, c, CONJURE, 300, 1000, 0);
    let left = *w.progress(c).unwrap();
    assert_eq!(left.kind, CONJURE);
    assert!((left.value - 0.3).abs() < 1e-6);
    // A step that has spent time leaves it alone; the next sub-action finds the same partway bar and holds it.
    sub_action_begin(&mut w, c, ANIMATION, 5);
    assert_eq!(*w.progress(c).unwrap(), left);
    sub_action_begin(&mut w, c, ANIMATION, 0);
    let held = *w.progress(c).unwrap();
    assert_eq!((held.kind, held.value, held.held), (left.kind, left.value, true));
}

/// A conjure begun after a held animation step takes the bar, and its first stored partway value releases the hold:
/// begin and store together over a creature's record (0x007A7300 around 0x007A3130).
#[test]
fn execute_a_conjure_after_a_held_step_takes_and_releases_the_bar() {
    let (mut w, c, _) = two_creatures();
    sub_action_begin(&mut w, c, CONJURE, 0);
    sub_action_end(&mut w, c, CONJURE, 700, 1000, 0);
    sub_action_begin(&mut w, c, ANIMATION, 0);
    sub_action_end(&mut w, c, ANIMATION, 100, 1000, 0);
    assert!(w.progress(c).unwrap().held);
    sub_action_begin(&mut w, c, CONJURE, 0);
    assert_eq!(*w.progress(c).unwrap(), bar(CONJURE, 0.0, true));
    sub_action_end(&mut w, c, CONJURE, 200, 1000, 0);
    let p = *w.progress(c).unwrap();
    assert!((p.value - 0.2).abs() < 1e-6);
    assert!(!p.held);
}

/// The action-bar floaty tells its movie only when the bar changed, first of all at once (`ActionBarFloaty::Update`
/// 0x00764B20, `Init` 0x00764AE0's -1.0), and a creature is given one only once it has a bar to show
/// (`UpdateInteractionMarker` 0x006A52C0).
#[test]
fn the_action_bar_floaty_sends_changes_only() {
    let mut bar = SubActionProgress::default();
    let mut sent = ActionBarSent::default();
    assert!(!wants_action_bar(&bar));
    assert_eq!(sent.update(&bar), Some((0.0, false)), "the first update always sends");
    assert_eq!(sent.update(&bar), None);
    bar.begin(CONJURE, 0);
    bar.end(CONJURE, 250, 1000, 0);
    assert!(wants_action_bar(&bar));
    assert_eq!(sent.update(&bar), Some((0.25, false)));
    assert_eq!(sent.update(&bar), None);
    bar.begin(ANIMATION, 0);
    assert_eq!(
        sent.update(&bar),
        Some((0.25, true)),
        "a held bar is sent though its value stood"
    );
}

/// A world's area with two creatures in it, the second a metre along +x.
fn two_creatures() -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let a = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
    let b = w.add(ObjectType::Creature, "b", "", area, Vec3::X);
    (w, a, b)
}

/// A bar an earlier use left partway, or held, is cleared once the next use's pending step has passed (0x007A83F0),
/// so the conjure that follows takes it from empty and an interrupted bar does not show on the next use.
#[test]
fn a_new_use_clears_a_bar_left_partway() {
    let (mut w, c, _) = two_creatures();
    sub_action_begin(&mut w, c, CONJURE, 0);
    sub_action_end(&mut w, c, CONJURE, 400, 1000, 0);
    sub_action_begin(&mut w, c, PENDING, 0);
    assert!(
        w.progress(c).unwrap().held,
        "the pending step finds the old bar partway"
    );
    sub_action_pending_done(&mut w, c);
    assert_eq!(*w.progress(c).unwrap(), SubActionProgress::default());
    sub_action_begin(&mut w, c, CONJURE, 0);
    assert!(!w.progress(c).unwrap().held);
}

/// A creature's record is its own: the conjure fills the caster's bar and no one else's.
#[test]
fn a_conjure_fills_the_casters_bar_only() {
    let (mut w, a, b) = two_creatures();
    sub_action_begin(&mut w, a, CONJURE, 0);
    sub_action_end(&mut w, a, CONJURE, 500, 1000, 0);
    assert_eq!(w.progress(a).unwrap().value, 0.5);
    assert_eq!(*w.progress(b).unwrap(), SubActionProgress::default());
}

/// Only a creature owns progress. A value it is given shall be found by the
/// object's id, on the object's own entity and in a world the object is moved into; once the object is destroyed
/// its id shall find none.
#[test]
fn only_creatures_have_progress_and_keep_it_when_moved_into_another_world() {
    /// Fixture: the progress an object is given.
    const GIVEN: f32 = 0.5;
    let mut made = World::default();
    let area = made.add(ObjectType::Area, "a", "", made.module(), Vec3::ZERO);
    let door = made.add(ObjectType::Placeable, "door", "", area, Vec3::ZERO);
    assert!(made.progress(door).is_none());
    let p = made.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    assert!(
        made.progress(p).is_some_and(|x| *x == SubActionProgress::default()),
        "made without it"
    );
    made.progress_mut(p).unwrap().set(GIVEN);
    let entity = made.entity_of(p).unwrap();
    assert!(
        made.ecs()
            .get::<SubActionProgress>(entity)
            .is_some_and(|x| x.value == GIVEN),
        "on its entity"
    );
    let mut ecs = bevy_ecs::world::World::new();
    World::install(&mut ecs);
    let w = made.move_into(&mut ecs);
    assert!(w.progress(door).is_none());
    assert!(
        w.progress(p).is_some_and(|x| x.value == GIVEN),
        "moved in with the object"
    );
    w.destroy(p);
    assert!(w.progress(p).is_none(), "gone with the object");
}

/// A world with one creature standing at (4, 5, 0), its model posed with the nodes given.
fn target_with_nodes(nodes: Vec<(i32, Vec3)>) -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let t = w.add(ObjectType::Creature, "t", "", area, Vec3::new(4.0, 5.0, 0.0));
    w.model_state_mut(t).unwrap().posed.crust_nodes = nodes;
    (w, t)
}

/// `CProjectile::GetDestination` (0x007E7120) read once, the projectile's hook 3: with no target (+0x4C0 -1,
/// 0x007E7151) the point it keeps, though objects stand about; a model with the projectile's own hook, that node,
/// not the feet nor hook 1 (0x007E6F38); with no hook node found, the target's position (0x007E71AA), whether no
/// model is posed (the hook left, 0x007E6F29, 0x007E6F34) or it has neither the hook nor hook 1 (the hook stored as
/// 1 before hook 1 is looked for, 0x007E6F4A); a target gone, the point it keeps (0x007E71A8), dead or not while it
/// is there.
#[test]
fn get_destination_is_the_hook_node_else_the_feet_else_the_kept_point() {
    let (feet, kept) = (Vec3::new(4.0, 5.0, 0.0), Vec3::new(9.0, 8.0, 0.5));
    let (one, own) = (Vec3::new(4.0, 5.0, 1.2), Vec3::new(4.0, 5.0, 1.6));
    let hook_one = FALLBACK_TARGET_HOOK as i32;
    // (case, the target's nodes, no target, the target gone, where it flies, the hook after)
    #[rustfmt::skip]
    let rows = [
        ("no target", vec![(hook_one, one)], true, false, kept, 3),
        ("its own hook", vec![(hook_one, one), (3, own)], false, false, own, 3),
        ("no model posed", Vec::new(), false, false, feet, 3),
        ("neither hook", vec![(7, Vec3::new(4.0, 5.0, 2.0))], false, false, feet, FALLBACK_TARGET_HOOK),
        ("a target gone", vec![(hook_one, one)], false, true, kept, 3),
    ];
    for (case, nodes, untargeted, gone, to, hook) in rows {
        let (mut w, t) = target_with_nodes(nodes);
        if gone {
            w.destroy(t);
        }
        let target = if untargeted {
            crate::scripting::value::OBJECT_INVALID
        } else {
            t
        };
        let mut at = 3;
        assert_eq!(get_destination(&w, target, &mut at, kept), to, "{case}");
        assert_eq!(at, hook, "{case}: the hook");
    }
}

/// A model without the projectile's hook is aimed at its CrustHook1, and the projectile keeps hook 1 from then on
/// (0x007E6F4A): a later read asks for hook 1 first, though the model now has the old hook.
#[test]
fn get_destination_falls_back_to_hook_one_for_good() {
    let one = Vec3::new(4.0, 5.0, 1.2);
    let (mut w, t) = target_with_nodes(vec![(FALLBACK_TARGET_HOOK as i32, one)]);
    let mut hook = 3;
    assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), one);
    assert_eq!(hook, FALLBACK_TARGET_HOOK);
    w.model_state_mut(t)
        .unwrap()
        .posed
        .crust_nodes
        .push((3, Vec3::new(4.0, 5.0, 1.6)));
    assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), one);
    // A script's projectile is made with hook 0 (0x007E8522), which no model has: it too falls to hook 1.
    let mut zero = 0;
    assert_eq!(get_destination(&w, t, &mut zero, Vec3::ZERO), one);
    assert_eq!(zero, FALLBACK_TARGET_HOOK);
}

/// Each read finds the target where it is now: a target that moves is followed, by its node and by its feet.
#[test]
fn get_destination_follows_a_moving_target() {
    let (mut w, t) = target_with_nodes(Vec::new());
    let mut hook = FALLBACK_TARGET_HOOK;
    assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), Vec3::new(4.0, 5.0, 0.0));
    w.place_mut(t).unwrap().position = Vec3::new(6.0, 5.0, 0.0);
    assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), Vec3::new(6.0, 5.0, 0.0));
    w.model_state_mut(t).unwrap().posed.crust_nodes = vec![(FALLBACK_TARGET_HOOK as i32, Vec3::new(6.0, 5.0, 1.2))];
    assert_eq!(get_destination(&w, t, &mut hook, Vec3::ZERO), Vec3::new(6.0, 5.0, 1.2));
}

/// Fixture: a straight flight far faster than any step here needs.
const FAST: crate::game::combat::ability::Flight = crate::game::combat::ability::Flight {
    initial: 100.0,
    acceleration: 0.0,
    min: 100.0,
    top: 100.0,
    simulation: false,
    mass: 0.0,
    static_collisions: false,
    dynamic_collisions: false,
    length: 0.0,
    width: 0.0,
};

/// A homing script projectile flies at its target's hook node, and keeps the hook its read fell back to
/// (`fly_projectiles`, `UpdateFlying` 0x007E9170 reading `GetDestination` each frame).
#[test]
fn a_script_projectile_keeps_the_hook_its_destination_fell_back_to() {
    let (mut w, t) = target_with_nodes(vec![(FALLBACK_TARGET_HOOK as i32, Vec3::new(4.0, 5.0, 1.2))]);
    let area = w.place(t).unwrap().area;
    let p = w.add(ObjectType::Projectile, "", "", area, Vec3::ZERO);
    w.insert_part(
        p,
        crate::game::effects::projectiles::Projectile {
            kind: 1,
            point: Vec3::ZERO,
            target: t,
            crust: 0,
            hook: 0,
            wide_angle: false,
            event_target: crate::scripting::value::OBJECT_INVALID,
            owner: crate::scripting::value::OBJECT_INVALID,
            base_item: 0,
            phase: crate::game::effects::projectiles::Phase::Flying,
            impact: None,
            flight: Some(FAST),
            flying: crate::game::combat::projectile::Flying::new(Vec3::ZERO),
            hits: Vec::new(),
            last: 0.0,
            ..Default::default()
        },
    );
    // Its launch reads the destination and keeps the hook it fell back to; nothing moves.
    w.clock_mut().now = 1.0;
    crate::game::effects::projectiles::fly_projectiles(&mut w, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
    assert_eq!(w.projectile(p).unwrap().hook, FALLBACK_TARGET_HOOK);
    // Its next step reaches the node, where it arrives.
    w.clock_mut().now = 2.0;
    let ended =
        crate::game::effects::projectiles::fly_projectiles(&mut w, &mut |_, _, _| None, &mut |_, _, _, _| Vec::new());
    let [(_, Some(arrived))] = &ended[..] else {
        panic!("one arrival: {ended:?}");
    };
    assert!(
        arrived.at.distance(Vec3::new(4.0, 5.0, 1.2)) < 0.011,
        "{:?}",
        arrived.at
    );
}

/// The AI review's proof of the same fault as `proof_ability_unmarked_cast_has_no_impact` (its finding 2).
#[test]
fn audit_ai_unmarked_cast_clip_has_no_synthetic_impact() {
    // UseAbility 0x007A7440 queues a nonzero cast row. OnAnimationEvent 0x006C0BF0 dispatches
    // its event 7. This two-second clip has no impact, load or fire events.
    let impacts = cast_impacts(Some(&[]), false, [None; 3], 0.0);
    assert!(
        impacts.times().is_empty(),
        "unexpected impacts at {:?}",
        impacts.times()
    );
}

/// UseAbility (0x007A7440) only queues the animation for a nonzero CastAnim. Without a mark, neither
/// OnAnimationEvent (0x006C0BF0) nor OnAnimEventProjectileLoad (0x006B6F60) raises an impact.
#[test]
fn proof_ability_unmarked_cast_has_no_impact() {
    let impacts = cast_impacts(Some(&[]), false, [None; 3], 0.0);
    assert_eq!(impacts.times().len(), 0);
}

/// CCObject::OnAnimationEvent (0x00694EE0) dispatches event 9 to load and event 10 to launch (0x006985A0).
#[test]
fn proof_ability_load_alone_never_launches() {
    assert_eq!(impact_event(true, [None, Some(0.25), None]), None);
}

/// Event 7 (0x006C0BF0) and a projectile-less load (0x006B6F60) each call RaiseAbilityImpact (0x006AF430).
#[test]
fn proof_ability_direct_hit_and_load_both_count() {
    let marks = [Some(0.25), Some(0.5), None];
    let impacts = cast_impacts(Some(&[0.25]), false, marks, 0.0);
    assert_eq!(impacts.times(), &[0.25, 0.5]);
}

/// Each case 7 (0x006C0BF0) on the current clip with a live record increments the counter (0x006AF430).
#[test]
fn proof_ability_ninth_mark_is_delivered() {
    let times = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9];
    let mut impacts = cast_impacts(Some(&times), false, [Some(0.1), None, None], 0.0);
    assert_eq!(impacts.due(1.0), 9);
}
