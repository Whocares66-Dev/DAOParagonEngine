//! The creature's requirements: perception at its update, who is taken in, who is let go, and the two events its script
//! hears (`CCCreature::UpdatePerception` 0x006B89B0, `FindPerceptionNewcomers` 0x006B8540, `IsStillPerceived`
//! 0x006A8D60).

use super::*;
use crate::gui::GameMode;
use crate::scripting::commands::names::{IS_PARTY_PERCEIVING_HOSTILES, SET_OBJECT_ACTIVE, TRIGGER_PERCEPTION};
use crate::scripting::event_types::perception;
use crate::world::rooms::RoomMask;

/// One frame of 16 ms.
const FRAME: [f32; 1] = [16.0];
/// The usual perception range, in metres.
const RANGE: f32 = 10.0;
/// The other's group: the perceiver's own, or one the default matrix makes hostile to it.
const FRIEND: i32 = 0;
const HOSTILE: i32 = 1;

/// Whether a creature is taken into the perceiver's set, or kept there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Set {
    In,
    Out,
}

/// How the host sees the other from the perceiver.
#[derive(Clone, Copy, PartialEq)]
enum View {
    Clear,
    Blind,
    RoomUnseen,
}

/// The APPEARs told to `to` of `of`, their ints.
fn appears_of(w: &mut World, to: u32, of: u32) -> Vec<Vec<i32>> {
    told(w, to)
        .into_iter()
        .filter(|e| e.0 == APPEAR && e.1 == of)
        .map(|e| e.2)
        .collect()
}

/// A newcomer: its group and stealth mode.
#[derive(Clone, Copy, PartialEq)]
enum Who {
    Friend,
    Hostile,
    HiddenFriend,
    HiddenHostile,
}

impl Who {
    fn group(self) -> i32 {
        if matches!(self, Self::Hostile | Self::HiddenHostile) {
            HOSTILE
        } else {
            FRIEND
        }
    }
    fn stealth(self) -> i32 {
        i32::from(matches!(self, Self::HiddenFriend | Self::HiddenHostile))
    }
}

/// Where a newcomer stands: 5 m off on the ground, past the 10 m range, 10 m off in three dimensions, 11 m above.
const NEAR: Vec3 = Vec3::new(5.0, 0.0, 0.0);
const PAST: Vec3 = Vec3::new(15.0, 0.0, 0.0);
const EDGE: Vec3 = Vec3::new(6.0, 0.0, 8.0);
const ABOVE: Vec3 = Vec3::new(0.0, 0.0, 11.0);

/// When a creature's update meets one of its area within its range that it does not perceive, perception shall
/// immediately take it in or pass it by, with APPEAR (25), as the row says. [FindPerceptionNewcomers 0x006B8540: the
/// range 0x006B8790-0x006B879D, the hostile's sight 0x006B88C8 and 0x006B88DF, its stealth 0x006B887A, 0x006B890D;
/// AddPerceived 0x006B3240, SendPerceptionAppear 0x006AFCF0, its ints 0x006AFDAE. LoadFromTemplate
/// 0x0071F60D supplies the creature's own range.]
#[test]
fn a_newcomer_in_range_is_taken_in_by_the_rules_of_its_kind() {
    use {View::*, Who::*};
    const HIGH: Vec3 = Vec3::new(0.0, 28.0, 21.0); // 35 m away
    // (case, newcomer, sight, position, range, taken into the set, APPEAR integers)
    #[rustfmt::skip]
    let cases = [
        ("a friend out of sight", Friend, Blind, NEAR, RANGE, true, Some([0, 0, 0, 0])),
        ("a hostile in sight", Hostile, Clear, NEAR, RANGE, true, Some([1, 0, 0, 0])),
        ("a hostile out of sight", Hostile, Blind, NEAR, RANGE, false, None),
        ("a hostile in stealth, in sight", HiddenHostile, Clear, NEAR, RANGE, false, Some([1, 1, 0, 0])),
        ("a friend in stealth, unseen", HiddenFriend, Blind, NEAR, RANGE, true, Some([0, 1, 0, 0])),
        ("a friend in a room not seen", Friend, RoomUnseen, NEAR, RANGE, false, None),
        ("a friend past the range", Friend, Clear, PAST, RANGE, false, None),
        ("a friend at the range in 3-D", Friend, Clear, EDGE, RANGE, true, Some([0, 0, 0, 0])),
        ("a friend above the range", Friend, Clear, ABOVE, RANGE, false, None),
        ("a hostile within 40 m", Hostile, Clear, HIGH, 40.0, true, Some([1, 0, 0, 0])),
        ("a hostile beyond 30 m", Hostile, Clear, HIGH, 30.0, false, None),
    ];
    for (name, who, view, at, range, taken, appear) in cases {
        let (mut w, area) = world();
        let (me, other) = perceiver_and(&mut w, area, who.group(), at, range);
        template_field(&mut w, other, "creature.concealment.stealth_mode", who.stealth());
        let mut sight = Sight::default();
        match view {
            Clear => {}
            Blind => sight.blind.push((me, other)),
            RoomUnseen => room_unseen(&mut w, &mut sight, me, other),
        }
        frames(&mut w, &sight, &FRAME);
        assert_eq!(perceives(&mut w, me, other), taken, "{name}");
        assert_eq!(
            appears_of(&mut w, me, other),
            appear.map(Vec::from).as_slice(),
            "{name}"
        );
    }
}

/// UpdatePerception (0x006B89B0) tests the perceiver at its turn. Only the
/// search targets carry the creature tree's active and alive flags from frame start.
#[test]
fn a_guard_activated_during_an_earlier_turn_perceives_at_its_first_update() {
    let (mut w, area) = world();
    let hero = leader(&mut w, Vec3::ZERO);
    crate::ai::ai_level::update_ai_level(&mut w, hero);
    let guard = creature(&mut w, area, HOSTILE, Vec3::new(3.0, 0.0, 0.0));
    perception_range(&mut w, guard, RANGE);
    call(&mut w, hero, SET_OBJECT_ACTIVE, &[O(guard), I(0), I(0), I(0)]);

    let mut turns = Vec::new();
    let mut f = crate::scripting::delivery::functions(&mut w);
    update_creatures(&mut f.game, FRAME[0], false, &Sight::default(), &mut |game, id| {
        turns.push(id);
        if id == hero {
            call(game.world, hero, SET_OBJECT_ACTIVE, &[O(guard), I(1), I(0), I(0)]);
        }
    });
    assert_eq!(turns, [hero, guard]);
    assert!(perceives(&mut w, guard, hero));
    assert_eq!(appears_of(&mut w, guard, hero), [vec![1, 0, 0, 0]]);
}

/// SendAmbientContinue (0x007F27B3) updates a released creature before the
/// next tree rebuild. An actor the script just hid must stay out of its sight.
#[test]
fn an_ambient_release_does_not_reacquire_a_deactivated_target_from_the_previous_tree() {
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::X, RANGE);
    frames(&mut w, &Sight::default(), &FRAME);
    assert!(perceives(&mut w, me, foe));
    told(&mut w, me);

    call(&mut w, me, SET_OBJECT_ACTIVE, &[O(foe), I(0), I(0), I(0)]);
    assert!(!w.activity(foe).unwrap().active);
    crate::conversation::scene_objects::send_ambient_continue(
        &mut crate::scripting::delivery::functions(&mut w).game,
        me,
    );
    let events: Vec<_> = told(&mut w, me)
        .into_iter()
        .filter_map(|(kind, id, _)| (id == foe).then_some(kind))
        .collect();
    assert_eq!(events, [DISAPPEAR]);
    assert!(!perceives(&mut w, me, foe));
}

/// Both IsStillPerceived (0x006A8D60) and KDCreatureNode::SetCreature
/// (0x0067A2F0) ask IsActive before the deactivation animation has finished.
#[test]
fn a_hostile_playing_its_deactivation_is_lost_and_not_reacquired() {
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(3.0, 0.0, 0.0), RANGE);
    frames(&mut w, &Sight::default(), &FRAME);
    assert!(perceives(&mut w, me, foe));
    told(&mut w, me);

    // The spider queen's disappearance in orz530cr_spider_queen.
    call(&mut w, me, SET_OBJECT_ACTIVE, &[O(foe), I(0), I(649), I(0)]);
    let state = w.activity(foe).unwrap();
    assert!(state.active && state.deactivating);
    frames(&mut w, &Sight::default(), &FRAME);
    assert!(!perceives(&mut w, me, foe));
    let events: Vec<_> = told(&mut w, me)
        .into_iter()
        .filter_map(|(kind, id, _)| (id == foe).then_some(kind))
        .collect();
    assert_eq!(events, [DISAPPEAR]);
}

/// When no template has loaded a creature's stats, perception shall never take in a newcomer, even a friend a metre
/// off: its range is the constructor's 0.0 until a template's read sets it. [CCCreatureStats::CCCreatureStats
/// 0x0071E940: 0x0071E970..0x0071E976; FindPerceptionNewcomers 0x006B8540, the query at its own range]
#[test]
fn a_creature_no_template_loaded_meets_no_newcomer() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, FRIEND, Vec3::ZERO);
    let friend = creature(&mut w, area, FRIEND, Vec3::new(1.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &FRAME);
    assert!(!perceives(&mut w, me, friend));
    assert!(told(&mut w, me).iter().all(|e| e.0 != APPEAR), "no APPEAR");
}

/// Whenever a creature perceives another, perception shall never take it in again nor queue a second APPEAR for it, and
/// never take the creature in itself. [FindPerceptionNewcomers 0x006B8540: itself 0x006B882D, one perceived 0x006B8845]
#[test]
fn a_creature_is_taken_in_once_and_never_itself() {
    let (mut w, area) = world();
    let (me, friend) = perceiver_and(&mut w, area, FRIEND, Vec3::new(3.0, 0.0, 0.0), RANGE);
    frames(&mut w, &Sight::default(), &FRAME);
    let first = told(&mut w, me);
    assert_eq!(first.iter().filter(|e| e.0 == APPEAR && e.1 == friend).count(), 1);
    assert!(first.iter().all(|e| e.1 != me), "never itself");
    frames(&mut w, &Sight::default(), &[16.0, 16.0]);
    assert!(appears_of(&mut w, me, friend).is_empty(), "never again");
    assert!(!perceives(&mut w, me, me));
}

/// In a mode other than explore or combat, perception shall never take a newcomer in; at the creature's first update in
/// explore or combat it shall take each in with its APPEAR. [UpdatePerception 0x006B89B0, called through the mode's
/// slot +0x4C at 0x006BE786: GameModeExplore and GameModeCombat alone]
#[test]
fn nothing_is_perceived_outside_explore_and_combat() {
    for held in [GameMode::Dialog, GameMode::Loading, GameMode::Cutscene] {
        for after in [GameMode::Explore, GameMode::Combat] {
            let (mut w, area) = world();
            let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(5.0, 0.0, 0.0), RANGE);
            w.game_mode_controller_mut().set_mode_for_test(held);
            frames(&mut w, &Sight::default(), &[16.0, 16.0]);
            assert!(!perceives(&mut w, me, foe), "{held:?}");
            assert!(told(&mut w, me).is_empty(), "{held:?}");
            w.game_mode_controller_mut().set_mode_for_test(after);
            frames(&mut w, &Sight::default(), &FRAME);
            assert!(perceives(&mut w, me, foe), "{held:?} then {after:?}");
            assert_eq!(
                appears_of(&mut w, me, foe),
                [vec![1, 0, 0, 0]],
                "{held:?} then {after:?}"
            );
        }
    }
}

/// A change a lost row makes between two updates, given the host's sight, the perceiver and the other.
type Change = fn(&mut World, &mut Sight, u32, u32);

fn destroyed(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    w.destroy(b);
}
fn to_another_area(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.put_in_area(b, elsewhere);
}
fn room_unseen(_: &mut World, s: &mut Sight, a: u32, b: u32) {
    // B sees A, but A cannot see B. Their visible masks overlap, so the
    // leaf must test B's own bit.
    let hall = RoomMask::from_index(0);
    let cellar = RoomMask::from_index(1);
    s.rooms.push((a, Some(RoomMasks { own: hall, seen: hall })));
    s.rooms.push((
        b,
        Some(RoomMasks {
            own: cellar,
            seen: RoomMask::ALL,
        }),
    ));
}
fn killed(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    set(w, b, HEALTH, CURRENT, 0.0);
}
fn made_inactive(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    w.activity_mut(b).unwrap().active = false;
}
fn sixty_on_the_ground(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    w.place_mut(b).unwrap().position = Vec3::new(36.0, 48.0, 0.0);
}
fn hostile_in_stealth(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    call(w, b, SET_GROUP_ID, &[O(b), I(HOSTILE)]);
    template_field(w, b, "creature.concealment.stealth_mode", 1);
}
fn put_61_off(w: &mut World, _: &mut Sight, a: u32, _: u32) {
    crate::world::placement::put_with_snap(w, &crate::game::NoTables, a, Vec3::new(-56.0, 5.0, 0.0));
}
fn above_unseen(w: &mut World, s: &mut Sight, a: u32, b: u32) {
    w.place_mut(b).unwrap().position = Vec3::new(59.0, 0.0, 100.0);
    s.blind.push((a, b));
}
fn far_below(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    w.place_mut(b).unwrap().position = Vec3::new(36.0, 47.0, -300.0);
}
fn past_own_range(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    w.place_mut(b).unwrap().position = Vec3::new(40.0, 0.0, 0.0);
}
fn out_of_sight(_: &mut World, s: &mut Sight, a: u32, b: u32) {
    s.blind.push((a, b));
}
fn friend_in_stealth(w: &mut World, _: &mut Sight, _: u32, b: u32) {
    template_field(w, b, "creature.concealment.stealth_mode", 1);
}
fn put_21_off(w: &mut World, _: &mut Sight, a: u32, _: u32) {
    crate::world::placement::put_with_snap(w, &crate::game::NoTables, a, Vec3::new(-16.0, 0.0, 0.0));
}

/// When a creature's update finds one it perceives changed as the row says, perception shall immediately let it go with
/// DISAPPEAR (26), its flag 0 the hostility then and no int, or keep it and queue nothing. [UpdatePerception
/// 0x006B89B0: the walk 0x006B8AE1, DISAPPEAR 0x006B8BB8, its flag 0x006B8BCA..0x006B8BD4 and no SetInteger,
/// 0x006B8BEA; IsStillPerceived 0x006A8D60: 60.0 on the ground (0x00ADEF18, Distance2D 0x0067A000), no range and no
/// segment asked (0x006A8E8E)]
#[test]
fn a_perceived_creature_is_let_go_by_the_rules_of_staying() {
    // (case, its group, the change, DISAPPEAR's flag 0 where it is let go)
    const CASES: [(&str, i32, Change, Option<bool>); 14] = [
        ("destroyed, a hostile", HOSTILE, destroyed, Some(false)),
        ("in another area", HOSTILE, to_another_area, Some(true)),
        ("in a room not seen", FRIEND, room_unseen, Some(false)),
        ("dead", HOSTILE, killed, Some(true)),
        ("inactive", FRIEND, made_inactive, Some(false)),
        ("60 m away on the ground", HOSTILE, sixty_on_the_ground, Some(true)),
        ("hostile and in stealth", FRIEND, hostile_in_stealth, Some(true)),
        ("the perceiver put 61 m off", HOSTILE, put_61_off, Some(true)),
        ("59 m off, high above, unseen", HOSTILE, above_unseen, None),
        ("47 m off on the ground, 300 m below", HOSTILE, far_below, None),
        ("40 m off, past its own range", HOSTILE, past_own_range, None),
        ("out of sight within the range", HOSTILE, out_of_sight, None),
        ("a friend in stealth", FRIEND, friend_in_stealth, None),
        ("the perceiver put 21 m off", HOSTILE, put_21_off, None),
    ];
    for (name, group, change, disappear) in CASES {
        let (mut w, area) = world();
        let (me, other) = perceiver_and(&mut w, area, group, Vec3::new(5.0, 0.0, 0.0), RANGE);
        let mut sight = Sight::default();
        frames(&mut w, &sight, &FRAME);
        assert!(perceives(&mut w, me, other), "in range before the change: {name}");
        told(&mut w, me);
        change(&mut w, &mut sight, me, other);
        frames(&mut w, &sight, &FRAME);
        assert_eq!(perceives(&mut w, me, other), disappear.is_none(), "{name}");
        let lost: Vec<(Vec<i32>, i32)> = std::iter::from_fn(|| w.next_given_to())
            .filter(|(to, q)| *to == me && q.event.kind == DISAPPEAR && q.event.data.get(perception::OTHER) == other)
            .map(|(_, q)| (q.event.data.ints().to_vec(), q.event.data.get(perception::LOST_HOSTILE)))
            .collect();
        assert_eq!(
            lost,
            disappear
                .map(|h| (Vec::new(), i32::from(h)))
                .into_iter()
                .collect::<Vec<_>>(),
            "{name}"
        );
    }
}

/// When a script puts a creature or one it perceives elsewhere, perception shall raise no event immediately: the next
/// update decides. [SetPosition 0x006B5EF0 through 0x006B2F70 touches neither +0xC18, +0xC28 nor +0xC38]
#[test]
fn a_put_raises_no_perception_event() {
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(5.0, 0.0, 0.0), RANGE);
    // Each with a range, as a template's load gives one: the foe perceives `me` back.
    perception_range(&mut w, foe, RANGE);
    frames(&mut w, &Sight::default(), &FRAME);
    told(&mut w, me);
    crate::world::placement::put_with_snap(&mut w, &crate::game::NoTables, me, Vec3::new(-80.0, 0.0, 0.0));
    crate::world::placement::put_with_snap(&mut w, &crate::game::NoTables, foe, Vec3::new(80.0, 0.0, 0.0));
    assert!(
        crate::test_support::events(&mut w)
            .iter()
            .all(|e| e.0 != me && e.0 != foe)
    );
    assert!(perceives(&mut w, me, foe) && perceives(&mut w, foe, me));
}

/// When one update lets several go and meets a newcomer, perception shall queue in this order: each DISAPPEAR in
/// ascending id, whatever the order they were taken in, then the newcomer's APPEAR. [UpdatePerception 0x006B89B0: the
/// set's walk 0x006B8AE1, 0x006B8CBB, then FindPerceptionNewcomers at 0x006B8CE7; AddPerceived 0x006B3240's std::set]
#[test]
fn the_lost_are_let_go_in_ascending_id_before_the_newcomers_are_met() {
    let (mut w, area) = world();
    let (me, low) = perceiver_and(&mut w, area, FRIEND, Vec3::new(50.0, 0.0, 0.0), RANGE);
    let high = creature(&mut w, area, FRIEND, Vec3::new(5.0, 0.0, 0.0));
    let newcomer = creature(&mut w, area, FRIEND, Vec3::new(0.0, 50.0, 0.0));
    frames(&mut w, &Sight::default(), &FRAME);
    assert_eq!(told(&mut w, me), [(APPEAR, high, vec![0, 0, 0, 0])]);
    w.place_mut(low).unwrap().position = Vec3::new(6.0, 0.0, 0.0);
    frames(&mut w, &Sight::default(), &FRAME);
    assert_eq!(told(&mut w, me), [(APPEAR, low, vec![0, 0, 0, 0])]);
    w.place_mut(low).unwrap().position = Vec3::new(70.0, 0.0, 0.0);
    w.place_mut(high).unwrap().position = Vec3::new(0.0, -70.0, 0.0);
    w.place_mut(newcomer).unwrap().position = Vec3::new(0.0, 3.0, 0.0);
    frames(&mut w, &Sight::default(), &FRAME);
    let order: Vec<(i32, u32)> = told(&mut w, me).into_iter().map(|e| (e.0, e.1)).collect();
    assert_eq!(order, [(DISAPPEAR, low), (DISAPPEAR, high), (APPEAR, newcomer)]);
}

/// What puts a perceiver out of perception's reach, given the host's sight.
type Put = fn(&mut World, &mut Sight, u32);

fn dies(w: &mut World, _: &mut Sight, me: u32) {
    set(w, me, HEALTH, CURRENT, 0.0);
}
fn leaves_every_area(w: &mut World, _: &mut Sight, me: u32) {
    w.put_in_area(me, OBJECT_INVALID);
}
fn leaves_every_room(_: &mut World, s: &mut Sight, me: u32) {
    s.rooms.push((me, None));
}
fn enters_unindexed_room(_: &mut World, s: &mut Sight, me: u32) {
    let own = RoomMask::from_index(128);
    let seen = RoomMask::from_index(0);
    s.rooms.push((me, Some(RoomMasks { own, seen })));
}

/// Whenever a creature is dead, in no area or in no room, perception shall at its next update change nothing: its set
/// stands (OnHealthChanged 0x006BC4B0 already cleared it on death), it takes in no newcomer and it is told
/// nothing. [UpdatePerception 0x006B89B0: dead 0x006B89F8, no area
/// 0x006B8A0B, no room 0x006B8A1D, each to 0x006B8D08]
#[test]
fn a_dead_arealess_or_roomless_perceiver_keeps_its_set() {
    // (case, what puts it so, the friend still in its set after: the death empties the set)
    const CASES: [(&str, Put, Set); 4] = [
        ("dead", dies, Set::Out),
        ("in no area", leaves_every_area, Set::In),
        ("in no room", leaves_every_room, Set::In),
        ("a room without an own bit", enters_unindexed_room, Set::In),
    ];
    for (name, put, kept) in CASES {
        let (mut w, area) = world();
        let (me, friend) = perceiver_and(&mut w, area, FRIEND, Vec3::new(5.0, 0.0, 0.0), RANGE);
        let mut sight = Sight::default();
        frames(&mut w, &sight, &FRAME);
        told(&mut w, me);
        put(&mut w, &mut sight, me);
        // The friend walks past the kept range, and a newcomer and a change of hostility come.
        w.place_mut(friend).unwrap().position = Vec3::new(500.0, 0.0, 0.0);
        let newcomer = creature(&mut w, area, FRIEND, Vec3::new(3.0, 0.0, 0.0));
        call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(0), I(1)]);
        frames(&mut w, &sight, &[16.0, 16.0]);
        assert_eq!(perceives(&mut w, me, friend), kept == Set::In, "{name}");
        assert!(!perceives(&mut w, me, newcomer), "{name}");
        assert!(
            told(&mut w, me).iter().all(|e| e.0 != APPEAR && e.0 != DISAPPEAR),
            "{name}"
        );
    }
    // Back in a room, the next update lets the far one go.
    let (mut w, area) = world();
    let (me, friend) = perceiver_and(&mut w, area, FRIEND, Vec3::new(5.0, 0.0, 0.0), RANGE);
    frames(&mut w, &Sight::default(), &FRAME);
    let mut roomless = Sight::default();
    leaves_every_room(&mut w, &mut roomless, me);
    w.place_mut(friend).unwrap().position = Vec3::new(500.0, 0.0, 0.0);
    frames(&mut w, &roomless, &FRAME);
    assert!(perceives(&mut w, me, friend));
    frames(&mut w, &Sight::default(), &FRAME);
    assert!(!perceives(&mut w, me, friend));
}

/// A creature's combatant type (+0xBD4): 0 fights, 1 stands by.
#[derive(Clone, Copy)]
enum Role {
    Fights = 0,
    Bystander = 1,
}

/// What becomes of the other: taken in with its APPEAR and later its DISAPPEAR, taken in with neither, or never taken
/// in (the perceiver not updated).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Outcome {
    Told,
    Silent,
    Skipped,
}

/// If one of two creatures has combatant type 1 and the other is no active party member, then perception shall never
/// queue APPEAR or DISAPPEAR between them. [SendPerceptionAppear 0x006AFCF0; UpdatePerception 0x006B8B3B-0x006B8B88,
/// the member's exception 0x006B8B53; CCCreature::Update's combatant block 0x006BE77F]
#[test]
fn a_non_combatant_outside_the_party_is_neither_told_of_nor_told() {
    use {Outcome::*, Role::*, Side::*};
    // (case, the perceiver's type, the other's, the other's side of the party, what becomes of the other)
    const CASES: [(&str, Role, Role, Side, Outcome); 4] = [
        ("both fight", Fights, Fights, Outsider, Told),
        ("the other a bystander", Fights, Bystander, Outsider, Silent),
        ("the other a bystander member", Fights, Bystander, Member, Told),
        ("the perceiver a bystander", Bystander, Fights, Outsider, Skipped),
    ];
    for (name, mine, theirs, side, outcome) in CASES {
        let (mut w, area) = world();
        let (me, other) = perceiver_and(&mut w, area, FRIEND, Vec3::new(5.0, 0.0, 0.0), RANGE);
        template_field(&mut w, me, "creature.profile.combatant", mine as i32);
        template_field(&mut w, other, "creature.profile.combatant", theirs as i32);
        if side == Member {
            joins_party(&mut w, other);
        }
        frames(&mut w, &Sight::default(), &FRAME);
        assert_eq!(perceives(&mut w, me, other), outcome != Skipped, "{name}");
        assert_eq!(appears_of(&mut w, me, other).is_empty(), outcome != Told, "{name}");
        w.place_mut(other).unwrap().position = Vec3::new(60.0, 0.0, 0.0);
        frames(&mut w, &Sight::default(), &FRAME);
        assert!(!perceives(&mut w, me, other), "{name}");
        let lost = told(&mut w, me).iter().any(|e| e.0 == DISAPPEAR && e.1 == other);
        assert_eq!(lost, outcome == Told, "{name}");
    }
}

/// If a creature's script has APPEAR or DISAPPEAR switched off, then perception shall never queue that event to it, its
/// set changing all the same. [SendPerceptionAppear 0x006AFCF0; UpdatePerception 0x006B8B81; the gate 0x00698490]
#[test]
fn an_event_switched_off_is_never_queued() {
    for off in [APPEAR, DISAPPEAR] {
        let (mut w, area) = world();
        let (me, other) = perceiver_and(&mut w, area, FRIEND, Vec3::new(5.0, 0.0, 0.0), RANGE);
        switch_off(&mut w, me, off);
        frames(&mut w, &Sight::default(), &FRAME);
        assert!(perceives(&mut w, me, other), "{off}");
        let mut kinds: Vec<i32> = told(&mut w, me).into_iter().map(|e| e.0).collect();
        w.place_mut(other).unwrap().position = Vec3::new(60.0, 0.0, 0.0);
        frames(&mut w, &Sight::default(), &FRAME);
        assert!(!perceives(&mut w, me, other), "{off}");
        kinds.extend(told(&mut w, me).into_iter().map(|e| e.0));
        let on = if off == APPEAR { DISAPPEAR } else { APPEAR };
        assert_eq!(kinds, [on], "{off} off");
    }
}

/// Who perceives in a seen-by-party row.
#[derive(Clone, Copy, PartialEq)]
enum Perceiver {
    Outsider,
    ControlledMember,
    Member,
}

/// The seen-by-party mark (+0xB80).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mark {
    Marked,
    Unmarked,
}

/// When an active party member takes a creature in, perception shall immediately mark it seen by the party; the
/// controlled creature's letting it go shall clear the mark, another's leave it. [AddPerceived 0x006B3240: 0x006B328B,
/// 0x006B3291; UpdatePerception 0x006B8C16, 0x006B8C2F; the mark +0xB80, which the selection ring reads]
#[test]
fn the_party_marks_what_it_takes_in() {
    use {Mark::*, Perceiver::*};
    // (case, the perceiver, the mark when taken in, when let go)
    const CASES: [(&str, Perceiver, Mark, Mark); 3] = [
        ("outside the party", Outsider, Unmarked, Unmarked),
        ("the controlled member", ControlledMember, Marked, Unmarked),
        ("a member not controlled", Member, Marked, Marked),
    ];
    let mark = |w: &World, c: u32| {
        if w.creature_data(c).seen_by_party {
            Marked
        } else {
            Unmarked
        }
    };
    for (name, who, taken, after) in CASES {
        let (mut w, area) = world();
        let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(5.0, 0.0, 0.0), RANGE);
        if who != Outsider {
            joins_party(&mut w, me);
        }
        if who == ControlledMember {
            control(&mut w, me);
        }
        frames(&mut w, &Sight::default(), &FRAME);
        assert!(perceives(&mut w, me, foe), "taken in at 5 m: {name}");
        assert_eq!(mark(&w, foe), taken, "{name}: taken in");
        w.place_mut(foe).unwrap().position = Vec3::new(90.0, 0.0, 0.0);
        frames(&mut w, &Sight::default(), &FRAME);
        assert!(!perceives(&mut w, me, foe), "lost at 90 m: {name}");
        assert_eq!(mark(&w, foe), after, "{name}: let go");
    }
}

/// When perception queues APPEAR or DISAPPEAR, perception shall give the event no creator (-1), its target field and
/// object 0 the other. [SendPerceptionAppear 0x006AFCF0: 0x006AFD95, 0x006AFDA3, 0x006AFDF7; UpdatePerception
/// 0x006B89B0: 0x006B8BB8..0x006B8BC2; neither writes +0x24, which GetEventCreator 0x006582A0 reads]
#[test]
fn perception_events_name_no_creator() {
    let (mut w, area) = world();
    let (me, other) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(5.0, 0.0, 0.0), RANGE);
    frames(&mut w, &Sight::default(), &FRAME);
    let mut sight = Sight::default();
    destroyed(&mut w, &mut sight, me, other);
    frames(&mut w, &sight, &FRAME);
    let mut kinds = Vec::new();
    for (_, q) in std::iter::from_fn(|| w.next_given_to()).filter(|(to, _)| *to == me) {
        if q.event.kind == APPEAR || q.event.kind == DISAPPEAR {
            kinds.push(q.event.kind);
            assert_eq!(q.event.creator, OBJECT_INVALID, "{}: no creator", q.event.kind);
            assert_eq!(
                (q.event.target, q.event.data.get(perception::OTHER)),
                (other, other),
                "{}",
                q.event.kind
            );
        }
    }
    assert_eq!(kinds, [APPEAR, DISAPPEAR]);
}

/// When perception queues APPEAR or DISAPPEAR, perception shall have changed the set before the handler runs:
/// IsPerceiving answers 1 in APPEAR's handler and 0 in DISAPPEAR's. [AddPerceived 0x006B3240 inserts before
/// SendPerceptionAppear; UpdatePerception queues DISAPPEAR at 0x006B8BEA and erases at 0x006B8C40, both before the
/// queue's delivery AIMaster::Update 0x0064AF00]
#[test]
fn the_handler_finds_the_set_already_changed() {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_OBJECT, GET_EVENT_TYPE, INT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::machine::{Op, Script};
    /// Scripts by name.
    struct Named(std::collections::HashMap<String, std::sync::Arc<Script>>);
    impl crate::scripting::events::Scripts for Named {
        fn load(&mut self, name: &str) -> Option<std::sync::Arc<Script>> {
            self.0.get(name).cloned()
        }
    }
    let print = |ops: &mut Vec<Op>| {
        ops.push(Op::Action {
            command: INT_TO_STRING,
            args: 1,
        });
        ops.push(Op::Action {
            command: PRINT_STRING,
            args: 2,
        });
    };
    // The handler prints the event's type, then IsPerceiving(OBJECT_SELF, GetEventObject(ev, 0)).
    #[rustfmt::skip]
    let mut ops = vec![
        Op::Const(I(0)),
        Op::Action { command: GET_CURRENT_EVENT, args: 0 },
        Op::Action { command: GET_EVENT_TYPE, args: 1 },
    ];
    print(&mut ops);
    ops.extend([
        Op::Const(I(0)),
        Op::Const(I(0)),
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_OBJECT,
            args: 2,
        },
        Op::SelfObject,
        Op::Action {
            command: IS_PERCEIVING,
            args: 2,
        },
    ]);
    print(&mut ops);
    ops.push(Op::Retn);
    let mut scripts = Named([("seen".to_owned(), std::sync::Arc::new(Script::assemble("seen", ops)))].into());
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(5.0, 0.0, 0.0), RANGE);
    w.script_state_mut(me).unwrap().script = "seen".into();
    frames(&mut w, &Sight::default(), &FRAME);
    let done = crate::scripting::events::dispatch(&mut w, &mut scripts, &crate::game::NO_TABLES);
    assert_eq!(done.log, ["25", "1"]);
    w.place_mut(foe).unwrap().position = Vec3::new(70.0, 0.0, 0.0);
    frames(&mut w, &Sight::default(), &FRAME);
    let done = crate::scripting::events::dispatch(&mut w, &mut scripts, &crate::game::NO_TABLES);
    assert_eq!(done.log, ["26", "0"]);
}

/// While the world is held, perception shall deliver none of its queued events, until the hold ends.
/// [AIMaster::AddEventDeltaTime 0x0064ACE0 from SendPerceptionAppear 0x006AFE21 and UpdatePerception 0x006B8BEA; the
/// queue's delivery AIMaster::Update 0x0064AF00, which a hold does not run]
#[test]
fn a_perception_event_waits_while_the_world_is_held() {
    let (mut w, area) = world();
    let (me, foe) = perceiver_and(&mut w, area, HOSTILE, Vec3::new(40.0, 0.0, 0.0), RANGE);
    w.set_held(true);
    assert_eq!(int(&mut w, me, TRIGGER_PERCEPTION, &[O(me), O(foe)]), 1);
    assert!(told(&mut w, me).is_empty(), "held: it waits");
    w.set_held(false);
    assert_eq!(told(&mut w, me), [(APPEAR, foe, vec![1, 0, 0, 0])]);
}

/// How the party's last hostile is let go.
type End = fn(&mut World, u32);

fn hostile_dies(w: &mut World, foe: u32) {
    set(w, foe, HEALTH, CURRENT, 0.0);
}
fn hostile_walks_off(w: &mut World, foe: u32) {
    w.place_mut(foe).unwrap().position = Vec3::new(60.5, 0.0, 0.0);
}

/// While a party member perceives a hostile, perception shall immediately answer IsPartyPerceivingHostiles 1, and 0
/// from the update that lets the last one go. [IsPartyPerceivingHostiles 0x0062F9F0 over the members' sets;
/// IsStillPerceived 0x006A8D60 with its 60.0]
#[test]
fn the_party_perceives_a_hostile_until_its_last_is_let_go() {
    const CASES: [(&str, End); 2] = [("dies", hostile_dies), ("walks 60.5 m off", hostile_walks_off)];
    for (name, end) in CASES {
        let (mut w, area) = world();
        let hero = leader(&mut w, Vec3::ZERO);
        perception_range(&mut w, hero, RANGE);
        let foe = creature(&mut w, area, HOSTILE, Vec3::new(5.0, 0.0, 0.0));
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Combat);
        let held = |w: &mut World| int(w, hero, IS_PARTY_PERCEIVING_HOSTILES, &[O(hero)]);
        frames(&mut w, &Sight::default(), &FRAME);
        assert_eq!(held(&mut w), 1, "{name}");
        w.place_mut(foe).unwrap().position = Vec3::new(48.0, 0.0, 0.0);
        frames(&mut w, &Sight::default(), &FRAME);
        assert_eq!(held(&mut w), 1, "{name}: 48 m off");
        assert!(told(&mut w, hero).iter().all(|e| e.0 != DISAPPEAR), "{name}");
        end(&mut w, foe);
        frames(&mut w, &Sight::default(), &FRAME);
        assert!(
            told(&mut w, hero).iter().any(|e| e.0 == DISAPPEAR && e.1 == foe),
            "{name}"
        );
        assert_eq!(held(&mut w), 0, "{name}");
    }
}

/// When a perceiver's room sees no room under a branch of its area's creature tree, perception shall at its next update
/// take in no one under it; once its room sees one of them, it shall. [the branch masks KDCreatureBranch::GetNodeMasks
/// 0x0067E420; FindPerceptionNewcomers' query with the perceiver's room's mask 0x006B8674]
#[test]
fn a_perceivers_query_passes_by_a_branch_of_rooms_its_room_cannot_see() {
    let (mut w, area) = world();
    let (me, friend) = perceiver_and(&mut w, area, FRIEND, Vec3::new(9.0, 0.0, 0.0), RANGE);
    let second = creature(&mut w, area, FRIEND, Vec3::new(9.5, 1.0, 0.0));
    let (hall, cellar) = (RoomMask::from_index(0), RoomMask::from_index(1));
    let below = Some(RoomMasks {
        own: cellar,
        seen: cellar,
    });
    let sight = |seen| Sight {
        rooms: vec![
            (me, Some(RoomMasks { own: hall, seen })),
            (friend, below),
            (second, below),
        ],
        ..Sight::default()
    };
    frames(&mut w, &sight(hall), &FRAME);
    let mut met = Vec::new();
    crate::world::area::creature_tree::candidates_near_into(&w, area, hall, Vec3::ZERO, RANGE, &mut met);
    assert!(
        !met.contains(&friend) && !met.contains(&second),
        "the branch was skipped"
    );
    assert!(!perceives(&mut w, me, friend) && !perceives(&mut w, me, second));
    let both = sight(RoomMask(hall.0 | cellar.0));
    frames(&mut w, &both, &FRAME);
    assert!(perceives(&mut w, me, friend) && perceives(&mut w, me, second));
}
