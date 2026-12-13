use super::ambient::{AMBIENT_ENABLED, AMBIENT_RANGE_SQUARED, AMBIENT_RUNNING, AMBIENT_SPAWNSTART, TABLE_AMBIENT};
use super::effects::{FLAG_EQUIPMENT_LOCK_SHIFT, FLAG_QUICKBAR_LOCK_SHIFT};
use super::events::ROAM_CHECK_MS;
use super::movement_sound::{RUSTLE_BASE, RUSTLE_DRAWS, RUSTLE_STEP};
use super::*;
use crate::game::combat::attack::swing::FLAG_MOVEMENT_DISABLED;
use crate::game::commands::Location;
use crate::game::effects::{EffectData, FLAG_DISABLE_INPUT};
use crate::game::party::membership::{in_party, set_follower_state};
use crate::game::party::selection::take_input_group_refreshes;
use crate::gui::GameMode;
use crate::input::modes::InputModes;
use crate::input::tables::Group;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

fn drained(w: &mut World) -> Vec<i32> {
    w.take_due_events_for_test().iter().map(|e| e.kind).collect()
}

/// A creature and the hero in one area, so the creature is at an AI level and updates.
fn setup() -> (World, u32) {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    (w, c)
}

/// `CCCreature::RefreshIsInParty` (0x006BD4D0): past the throttle, its last block (0x006BD600) tests the Combatant
/// field alone, so a creature `CCCreature::Update` does not run (inactive, in no AI level list, skipped by the
/// slice's budget) still has its pool state refreshed (CALL 0x006BD6DC, the dirty byte +0xC3D cleared) and its hand
/// items' stealth (CALL 0x006BD6E3, the dirty byte +0x7F8 cleared).
#[test]
fn refresh_is_in_party_0x006bd4d0_member_block_tests_combatant_alone() {
    let mut w = World::default();
    let far = w.add(ObjectType::Creature, "f", "", 99_999, Vec3::ZERO);
    w.activity_mut(far).unwrap().active = false;
    assert!(!updates(&w, far), "CCCreature::Update would not run it");
    assert!(client_update_combatant_block(&w, far));
    w.creature_data_mut(far).timers.effects_dirty = true;
    w.creature_data_mut(far).timers.stealth_dirty = true;
    client_update(&mut w, &crate::game::NO_TABLES, far, None);
    let t = &w.creature_data(far).timers;
    assert!(!t.effects_dirty, "RefreshPoolMemberState ran (0x006BBCE6)");
    assert!(!t.stealth_dirty, "RefreshHandItemStealth ran");
}

/// 0x006BD600 `JNZ 0x006BD6E8`: a creature whose Combatant (+0xBD4) is set skips the block; both dirty bytes stay
/// set.
#[test]
fn refresh_is_in_party_0x006bd4d0_a_combatant_skips_the_member_block() {
    let (mut w, c) = setup();
    w.creature_data_mut(c).profile.combatant = 1;
    w.creature_data_mut(c).timers.effects_dirty = true;
    w.creature_data_mut(c).timers.stealth_dirty = true;
    assert!(!client_update_combatant_block(&w, c));
    client_update(&mut w, &crate::game::NO_TABLES, c, None);
    let t = &w.creature_data(c).timers;
    assert!(t.effects_dirty && t.stealth_dirty);
}

/// The block is a `CCCreature`'s: an object that is no creature, or none, does not get into it.
#[test]
fn refresh_is_in_party_0x006bd4d0_member_block_is_a_creatures() {
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
    assert!(!client_update_combatant_block(&w, p));
    assert!(!client_update_combatant_block(&w, OBJECT_INVALID));
}

/// A world for `RefreshPoolMemberState` (0x006BBCB0): the hero, in the pool and controlled, with a quickbar, its
/// effects dirty (a new creature starts so, `InitMembers`), and another creature outside the pool.
fn pool_world() -> (World, u32, u32) {
    let (mut w, other) = setup();
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    take_input_group_refreshes(&mut w);
    w.interface_mut().quickbars.insert(hero, Default::default());
    mark_effects_dirty(&mut w, hero);
    (w, hero, other)
}

fn attribute(w: &World, id: u32, key: &str) -> Option<i32> {
    w.object_field(id, key).and_then(|v| v.word())
}

fn effect_of(id: i32, kind: i32, flags: i32, objects: Vec<u32>) -> EffectData {
    EffectData {
        id,
        kind,
        flags,
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            objects,
            ..crate::game::data_arrays::Lists::default()
        }),
        ..Default::default()
    }
}

fn link(id: i32, objects: Vec<u32>) -> EffectData {
    effect_of(id, crate::game::effects::holder::SUMMON_LINK, 0, objects)
}

/// 0x006BBCE0: with the dirty byte clear, nothing is read or set: a script's `SetCanChangeEquipment(0)` and the
/// bar's lock stay, though the effects say otherwise.
#[test]
fn refresh_pool_member_state_0x006bbcb0_does_nothing_while_clean() {
    let (mut w, hero, other) = pool_world();
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    take_input_group_refreshes(&mut w);
    w.creature_data_mut(hero).gear.can_change_equipment = false;
    w.interface_mut().quickbars.get_mut(&hero).unwrap().locked = true;
    w.effects_mut(hero).unwrap().push(link(1, vec![other, hero]));
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(attribute(&w, hero, "creature.gear.can_change_equipment"), Some(0));
    assert!(w.interface().quickbars[&hero].locked);
    assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
    assert!(take_input_group_refreshes(&mut w).is_empty());
}

/// 0x006BBCE6: the dirty byte is cleared ahead of the party and pool tests, so a creature outside the pool loses it
/// and gets nothing else.
#[test]
fn refresh_pool_member_state_0x006bbcb0_clears_the_dirty_byte_outside_the_pool_too() {
    let (mut w, _, other) = pool_world();
    mark_effects_dirty(&mut w, other);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, other);
    assert!(!w.creature_data(other).timers.effects_dirty);
    assert_eq!(attribute(&w, other, "creature.gear.can_change_equipment"), Some(1));
    assert_eq!(attribute(&w, other, "creature.summon_link.is_summoned"), Some(0));
    assert_eq!(attribute(&w, other, "creature.summon_link.summoned_creature"), None);
}

/// 0x006BBD00 and 0x006BBD1A: no party, or a creature not in its pool, sets nothing beyond the clear.
#[test]
fn refresh_pool_member_state_0x006bbcb0_needs_a_party_and_the_pool() {
    let (mut w, hero, _) = pool_world();
    let party = w.party();
    w.destroy(party);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert!(!w.creature_data(hero).timers.effects_dirty);
    assert_eq!(attribute(&w, hero, "creature.gear.can_change_equipment"), Some(1));
    assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
    assert!(take_input_group_refreshes(&mut w).is_empty());
}

/// 0x006BBD6D-0x006BBD78: the bar's lock is the effects' flag bit 8, set and cleared with it.
#[test]
fn refresh_pool_member_state_0x006bbcb0_locks_the_quickbar_by_flag_8() {
    let (mut w, hero, _) = pool_world();
    let lock = 1 << FLAG_QUICKBAR_LOCK_SHIFT;
    w.effects_mut(hero)
        .unwrap()
        .push(effect_of(1, crate::game::effects::TYPE_VISUAL_EFFECT, lock, vec![]));
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert!(w.interface().quickbars[&hero].locked);
    w.effects_mut(hero).unwrap().clear();
    mark_effects_dirty(&mut w, hero);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert!(!w.interface().quickbars[&hero].locked);
}

/// 0x006BBD84-0x006BBDA3: `CanChangeEquipment` is NOT flag bit 9: 1 with the bit clear, 0 with it set; bit 8 alone
/// leaves the equipment free.
#[test]
fn refresh_pool_member_state_0x006bbcb0_can_change_equipment_is_not_flag_9() {
    let (mut w, hero, _) = pool_world();
    let kind = crate::game::effects::TYPE_VISUAL_EFFECT;
    w.effects_mut(hero)
        .unwrap()
        .push(effect_of(1, kind, 1 << FLAG_QUICKBAR_LOCK_SHIFT, vec![]));
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(attribute(&w, hero, "creature.gear.can_change_equipment"), Some(1));
    w.effects_mut(hero)
        .unwrap()
        .push(effect_of(2, kind, 1 << FLAG_EQUIPMENT_LOCK_SHIFT, vec![]));
    mark_effects_dirty(&mut w, hero);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(attribute(&w, hero, "creature.gear.can_change_equipment"), Some(0));
}

/// 0x006BBDC9-0x006BBDCF: a pool member that is not the controlled creature asks for no input-group refresh; the
/// controlled one does.
#[test]
fn refresh_pool_member_state_0x006bbcb0_refreshes_input_groups_for_the_controlled_one_only() {
    let (mut w, hero, other) = pool_world();
    set_follower_state(&mut w, other, crate::game::party::membership::ACTIVE);
    assert!(crate::game::party::membership::in_pool(&w, other));
    take_input_group_refreshes(&mut w);
    mark_effects_dirty(&mut w, other);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, other);
    assert_eq!(
        attribute(&w, other, "creature.gear.can_change_equipment"),
        Some(1),
        "a pool member"
    );
    assert!(take_input_group_refreshes(&mut w).is_empty());
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(take_input_group_refreshes(&mut w), [hero]);
}

/// 0x006BBEAF-0x006BBED1: one link whose first object is another creature: summoned, no id.
#[test]
fn refresh_pool_member_state_0x006bbcb0_a_lone_link_to_another_is_summoned() {
    let (mut w, hero, other) = pool_world();
    w.effects_mut(hero).unwrap().push(link(1, vec![other, hero]));
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(1));
    assert_eq!(attribute(&w, hero, "creature.summon_link.summoned_creature"), Some(-1));
}

/// 0x006BBE7E-0x006BBED3: one link whose first object is the creature itself: not summoned, the link's second
/// object.
#[test]
fn refresh_pool_member_state_0x006bbcb0_a_lone_link_to_itself_names_its_summon() {
    let (mut w, hero, other) = pool_world();
    w.effects_mut(hero).unwrap().push(link(1, vec![hero, other]));
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
    assert_eq!(
        attribute(&w, hero, "creature.summon_link.summoned_creature"),
        Some(other as i32)
    );
}

/// 0x006BBE47 and 0x006BBE55: no link, or two, give 0 and -1.
#[test]
fn refresh_pool_member_state_0x006bbcb0_no_link_or_several_is_neither() {
    let (mut w, hero, other) = pool_world();
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
    assert_eq!(attribute(&w, hero, "creature.summon_link.summoned_creature"), Some(-1));
    w.effects_mut(hero).unwrap().push(link(1, vec![hero, other]));
    w.effects_mut(hero).unwrap().push(link(2, vec![hero, other]));
    mark_effects_dirty(&mut w, hero);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
    assert_eq!(attribute(&w, hero, "creature.summon_link.summoned_creature"), Some(-1));
}

/// 0x006BBDF0-0x006BBE05: only type 0x3F1 is matched; other effects beside one link leave it the lone link.
#[test]
fn refresh_pool_member_state_0x006bbcb0_counts_only_summon_links() {
    let (mut w, hero, other) = pool_world();
    let kind = crate::game::effects::TYPE_VISUAL_EFFECT;
    w.effects_mut(hero)
        .unwrap()
        .push(effect_of(1, kind, 0, vec![other, hero]));
    w.effects_mut(hero).unwrap().push(link(2, vec![hero, other]));
    w.effects_mut(hero)
        .unwrap()
        .push(effect_of(3, kind, 0, vec![hero, hero]));
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(attribute(&w, hero, "creature.summon_link.is_summoned"), Some(0));
    assert_eq!(
        attribute(&w, hero, "creature.summon_link.summoned_creature"),
        Some(other as i32)
    );
}

/// `CCCreature::MarkEffectsDirty` (0x0069EB30, `MOV byte ptr [ECX+0xBCD], 1` on the holder at +0x70): the
/// creature's effects-dirty byte (+0xC3D) is set and nothing else is written. A second mark leaves it set, and the
/// pool member's next refresh (`RefreshPoolMemberState` 0x006BBCB0) takes it.
#[test]
fn mark_effects_dirty_0x0069eb30_sets_the_dirty_byte_alone() {
    let mut w = World::default();
    let hero = w.hero();
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    let timers = |w: &World| w.creature_data(hero).timers;
    let clean = timers(&w);
    assert!(!clean.effects_dirty, "the refresh cleared the byte");
    let state = w.object_records(hero).unwrap();
    mark_effects_dirty(&mut w, hero);
    assert_eq!(
        timers(&w),
        UpdateTimers {
            effects_dirty: true,
            ..clean
        }
    );
    assert_eq!(w.object_records(hero).unwrap(), state, "the mark writes no attribute");
    mark_effects_dirty(&mut w, hero);
    assert!(timers(&w).effects_dirty);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert!(!timers(&w).effects_dirty, "the refresh took it");
}

/// `GetEffectsFlags` (0x00A64740) starts from the base word of slot 0xC (0x00A64749), the appearance's
/// DefaultEffectFlags, whatever its caller: `RefreshPoolMemberState` (0x006BBCB0) given the data takes the
/// equipment lock from that word too.
#[test]
fn refresh_pool_member_state_0x006bbcb0_takes_the_appearances_base_flags() {
    const LOCKED: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(
            crate::TABLE_APPEARANCE,
            "DefaultEffectFlags",
            crate::test_support::ANY,
            1 << FLAG_EQUIPMENT_LOCK_SHIFT,
        )],
        ..crate::test_support::Tables::NONE
    };
    let (mut w, _) = setup();
    let hero = w.hero();
    refresh_pool_member_state(&mut w, &LOCKED, hero);
    assert!(!w.creature_data(hero).gear.can_change_equipment);
}

#[test]
fn the_heartbeat_fires_strictly_past_its_interval() {
    let (mut w, c) = setup();
    w.creature_data_mut(c).heartbeat = Some(1.0);
    raise_update_events(&mut w, 500.0);
    raise_update_events(&mut w, 500.0);
    assert!(drained(&mut w).is_empty(), "a sum equal to the interval is not past it");
    raise_update_events(&mut w, 1.0);
    assert_eq!(drained(&mut w), [HEARTBEAT2]);
    assert_eq!(w.creature_data(c).timers.heartbeat_s, 0.0);
    w.creature_data_mut(c).heartbeat = Some(0.0);
    raise_update_events(&mut w, 5000.0);
    assert!(drained(&mut w).is_empty());
}

#[test]
fn roaming_beyond_the_radius_is_told_once() {
    let (mut w, c) = setup();
    w.creature_mut(c).unwrap().roam_radius = 5.0;
    w.place_mut(c).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
    // The timer passes 2,000 ms on the third frame; the check runs on the fourth.
    for _ in 0..3 {
        raise_update_events(&mut w, 1000.0);
    }
    assert!(drained(&mut w).is_empty());
    raise_update_events(&mut w, 1000.0);
    assert_eq!(drained(&mut w), [ROAM_DIST_EXCEEDED]);
    for _ in 0..8 {
        raise_update_events(&mut w, 1000.0);
    }
    assert!(drained(&mut w).is_empty(), "once until back inside");
    w.place_mut(c).unwrap().position = Vec3::new(1.0, 0.0, 0.0);
    for _ in 0..4 {
        raise_update_events(&mut w, 1000.0);
    }
    w.place_mut(c).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
    for _ in 0..4 {
        raise_update_events(&mut w, 1000.0);
    }
    assert_eq!(drained(&mut w), [ROAM_DIST_EXCEEDED]);
}

/// A creature with a roam radius and centre, at `at`, its roam timer at `timer_ms` and its told-flag `out`.
fn roamer(radius: f32, centre: Vec3, at: Vec3, timer_ms: f32, out: bool) -> (World, u32) {
    let (mut w, c) = setup();
    let area = w.place(c).unwrap().area;
    w.place_mut(c).unwrap().position = at;
    let o = w.creature_data_mut(c);
    o.roam_radius = radius;
    o.roam = Some(Location {
        area,
        position: centre,
        facing: 0.0,
        orientation: None,
    });
    w.creature_data_mut(c).timers.roam_ms = timer_ms;
    w.creature_data_mut(c).timers.roam_out = out;
    (w, c)
}

fn roam_timers(w: &World, c: u32) -> (f32, bool) {
    let t = w.creature_data(c).timers;
    (t.roam_ms, t.roam_out)
}

/// `CheckRoamDistance` (0x006A2D30): a radius of 0 (0x006A2D62 `JNP`) skips everything, the timer's count included.
#[test]
fn check_roam_distance_0x006a2d30_a_zero_radius_does_nothing() {
    let (mut w, c) = roamer(0.0, Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), 5000.0, false);
    check_roam_distance(&mut w, c, 100.0);
    assert_eq!(roam_timers(&w, c), (5000.0, false));
    assert_eq!(w.queue_len(), 0);
}

/// The timer must be past 2,000 ms (0x006A2D68 `CMP 0x7d0 / JLE`): at 2,000 it only counts the update.
#[test]
fn check_roam_distance_0x006a2d30_a_timer_not_past_2000_only_counts() {
    let (mut w, c) = roamer(5.0, Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), ROAM_CHECK_MS, false);
    check_roam_distance(&mut w, c, 100.0);
    assert_eq!(roam_timers(&w, c), (ROAM_CHECK_MS + 100.0, false));
    assert_eq!(w.queue_len(), 0);
}

/// Beyond the radius with the flag clear: ROAM_DIST_EXCEEDED (0x61) queued at once to the creature
/// (`AddEventDeltaTime(0, 0, ..)`), naming neither creator nor target (0x006A2DF5 sets the type alone), and the
/// flag set. The distance is 3-D: a height alone takes it beyond.
#[test]
fn check_roam_distance_0x006a2d30_beyond_the_radius_queues_the_event_and_sets_the_flag() {
    let (mut w, c) = roamer(5.0, Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), ROAM_CHECK_MS + 1.0, false);
    check_roam_distance(&mut w, c, 100.0);
    assert!(roam_timers(&w, c).1);
    let (to, q) = w.next_due_to().expect("the event is due now");
    assert_eq!(to, c);
    assert_eq!(
        (q.event.kind, q.event.creator, q.event.target),
        (ROAM_DIST_EXCEEDED, OBJECT_INVALID, OBJECT_INVALID)
    );
    assert_eq!(w.queue_len(), 0);
}

/// Beyond the radius with the flag already set: nothing queued, the flag stays.
#[test]
fn check_roam_distance_0x006a2d30_beyond_with_the_flag_set_queues_nothing() {
    let (mut w, c) = roamer(5.0, Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), ROAM_CHECK_MS + 1.0, true);
    check_roam_distance(&mut w, c, 100.0);
    assert!(roam_timers(&w, c).1);
    assert_eq!(w.queue_len(), 0);
}

/// A distance equal to the radius is within: the flag clears with no event, and the next time beyond is told again.
#[test]
fn check_roam_distance_0x006a2d30_at_the_radius_clears_the_flag_and_rearms() {
    let (mut w, c) = roamer(5.0, Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0), ROAM_CHECK_MS + 1.0, true);
    check_roam_distance(&mut w, c, 100.0);
    assert!(!roam_timers(&w, c).1);
    assert_eq!(w.queue_len(), 0);
    w.place_mut(c).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
    w.creature_data_mut(c).timers.roam_ms = ROAM_CHECK_MS + 1.0;
    check_roam_distance(&mut w, c, 100.0);
    assert!(roam_timers(&w, c).1);
    assert_eq!(drained(&mut w), [ROAM_DIST_EXCEEDED]);
}

/// A check zeroes the timer (0x006A2E2F) before the update's milliseconds are added (0x006A2E42).
#[test]
fn check_roam_distance_0x006a2d30_a_check_leaves_the_timer_at_the_updates_ms() {
    for at in [Vec3::new(1.0, 0.0, 0.0), Vec3::new(10.0, 0.0, 0.0)] {
        let (mut w, c) = roamer(5.0, Vec3::ZERO, at, 2500.0, false);
        check_roam_distance(&mut w, c, 30.0);
        assert_eq!(roam_timers(&w, c).0, 30.0);
    }
}

/// An unordered compare (0x006A2DAE `FCOMPP` / `TEST AH,0x5` / `JP`) is taken as within: a NaN radius or a NaN
/// distance clears the flag and queues nothing.
#[test]
fn check_roam_distance_0x006a2d30_an_unordered_compare_counts_as_within() {
    for (radius, at) in [
        (f32::NAN, Vec3::new(10.0, 0.0, 0.0)),
        (5.0, Vec3::new(f32::NAN, 0.0, 0.0)),
    ] {
        let (mut w, c) = roamer(radius, Vec3::ZERO, at, ROAM_CHECK_MS + 1.0, true);
        check_roam_distance(&mut w, c, 100.0);
        assert_eq!(roam_timers(&w, c), (100.0, false));
        assert_eq!(w.queue_len(), 0);
    }
}

/// The timer counts the creature's own update time (`ObjectTimer` +8, 0x006A2E3F), which the world pass gives, not
/// the frame's milliseconds handed in.
#[test]
fn check_roam_distance_0x006a2d30_counts_the_creatures_update_time_under_a_pass() {
    const FRAME: f32 = 999_999.0;
    let mut w = World::default();
    let hero = w.hero();
    {
        let o = w.creature_data_mut(hero);
        o.roam_radius = 5.0;
    }
    crate::game::party::selection::restore_selected(&mut w, hero, hero);
    crate::ai::ai_level::update_all_ai_levels(&mut w);
    crate::ai::ai_slice::run_pass(&mut w, 16.0, false, &mut |_, _| {});
    crate::ai::ai_slice::run_pass(&mut w, 1000.0, false, &mut |w, id| {
        if id == hero {
            check_roam_distance(w, id, FRAME);
        }
    });
    let own = w.update_ms(hero, FRAME);
    assert_ne!(own, FRAME);
    assert_eq!(roam_timers(&w, hero).0, own);
}

/// A rustle last at the origin with a threshold of 1.0, as a creature begins.
fn fresh_rustle() -> Rustle {
    Rustle {
        last: Vec3::ZERO,
        threshold: 1.0,
    }
}

/// `CCCreature::InitMembers` (0x006B4070): the rustle begins at the origin (+0x9F0 zeroed, 0x006B42F2) with a
/// squared threshold of 1.0 (+0xA00, `FLD1` at 0x006B42F0), and the effects-dirty byte (+0xC3D) set (0x006B4627).
#[test]
fn init_members_0x006b4070_begins_the_rustle_and_marks_the_effects_dirty() {
    assert_eq!(Rustle::default(), fresh_rustle());
    assert!(UpdateTimers::default().effects_dirty);
}

/// The table's answer in these tests: row 2 has a sound, others none.
fn vegetation_sound(row: i32) -> Option<String> {
    (row == 2).then(|| format!("veg/{row}"))
}

/// `UpdateVegetationSound` (0x006A5510): a refused movement sound (0x006A5557 `JZ`) ends the call with nothing
/// renewed and no `rand()` drawn.
#[test]
fn update_vegetation_sound_0x006a5510_a_refused_movement_sound_does_nothing() {
    let mut r = fresh_rustle();
    let mut random = crate::random::Randoms::default();
    let before = random;
    let at = Vec3::new(5.0, 0.0, 0.0);
    assert_eq!(
        update_vegetation_sound(&mut r, at, 2, &mut random, false, vegetation_sound),
        None
    );
    assert_eq!(r, fresh_rustle());
    assert_eq!(random, before);
}

/// The squared 3-D distance must be strictly above the threshold (0x006A55C9): equal, under or unordered ends the
/// call; a height alone counts.
#[test]
fn update_vegetation_sound_0x006a5510_needs_the_squared_3d_distance_past_the_threshold() {
    let mut random = crate::random::Randoms::default();
    let before = random;
    for at in [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.5, 0.5, 0.0),
        Vec3::new(f32::NAN, 0.0, 0.0),
    ] {
        let mut r = fresh_rustle();
        assert_eq!(
            update_vegetation_sound(&mut r, at, 2, &mut random, true, vegetation_sound),
            None
        );
        assert_eq!(r, fresh_rustle());
    }
    assert_eq!(random, before);
    // 0.9 m along and 0.5 m up: 1.06 squared, past 1.0.
    let mut r = fresh_rustle();
    let at = Vec3::new(0.9, 0.0, 0.5);
    assert_eq!(
        update_vegetation_sound(&mut r, at, 2, &mut random, true, vegetation_sound).as_deref(),
        Some("veg/2")
    );
}

/// A row of 0 or less (0x006A55DA `JLE`) ends the call with nothing renewed and no draw; the next step into
/// vegetation rustles.
#[test]
fn update_vegetation_sound_0x006a5510_a_row_of_0_or_less_renews_nothing() {
    let mut r = fresh_rustle();
    let mut random = crate::random::Randoms::default();
    let before = random;
    let at = Vec3::new(5.0, 0.0, 0.0);
    for row in [0, -1] {
        assert_eq!(
            update_vegetation_sound(&mut r, at, row, &mut random, true, vegetation_sound),
            None
        );
    }
    assert_eq!(r, fresh_rustle());
    assert_eq!(random, before);
    assert_eq!(
        update_vegetation_sound(&mut r, at, 2, &mut random, true, vegetation_sound).as_deref(),
        Some("veg/2")
    );
}

/// Past the gates the row is looked up (0x006A5629) and its event answered to be played at the creature
/// (0x006A5644).
#[test]
fn update_vegetation_sound_0x006a5510_looks_the_row_up_and_answers_its_sound() {
    let mut r = fresh_rustle();
    let mut random = crate::random::Randoms::default();
    let mut asked = None;
    let path = update_vegetation_sound(&mut r, Vec3::new(5.0, 0.0, 0.0), 3, &mut random, true, |row| {
        asked = Some(row);
        Some("veg/three".to_owned())
    });
    assert_eq!(asked, Some(3));
    assert_eq!(path.as_deref(), Some("veg/three"));
}

/// Past the gates the place and the threshold are renewed with one `rand()` (0x006A5655), `0.8 + 0.004 * (rand() %
/// 100)`, whether or not the table had a sound for the row.
#[test]
fn update_vegetation_sound_0x006a5510_renews_with_one_draw_sound_or_not() {
    for row in [2, 3] {
        let mut r = fresh_rustle();
        let mut random = crate::random::Randoms::default();
        let mut expected = random;
        let draw = expected.crt_rand();
        let at = Vec3::new(5.0, 0.0, 1.0);
        let path = update_vegetation_sound(&mut r, at, row, &mut random, true, vegetation_sound);
        assert_eq!(path.is_some(), row == 2);
        assert_eq!(random, expected, "exactly one draw");
        assert_eq!(r.last, at);
        let threshold = (f64::from(draw % RUSTLE_DRAWS) * RUSTLE_STEP + RUSTLE_BASE) as f32;
        assert_eq!(r.threshold, threshold);
        assert!((0.8..1.2).contains(&r.threshold));
    }
}

#[test]
fn a_statue_a_non_combatant_or_a_creature_in_no_level_list_runs_nothing() {
    let (mut w, c) = setup();
    let far = w.add(ObjectType::Creature, "f", "", 99_999, Vec3::ZERO);
    let statue_block = |w: &World| crate::frame::turn_of(w, c).is_some_and(|t| t.statue_block);
    assert!(statue_block(&w) && !updates(&w, far));
    w.creature_data_mut(c).statue.is_statue = true;
    let combatant_block = |w: &World| crate::frame::turn_of(w, c).is_some_and(|t| t.combatant_block);
    assert!(combatant_block(&w) && !statue_block(&w));
    w.creature_data_mut(c).profile.combatant = 1;
    assert!(updates(&w, c) && !combatant_block(&w));
}

/// Every game mode, `GM_INVALID` (GetGameMode's -1 with no mode object) included.
const ALL_MODES: [GameMode; 14] = {
    use crate::gui::GameMode::*;
    [
        Invalid,
        Explore,
        Combat,
        Dead,
        Gui,
        Dialog,
        Cutscene,
        FlyCam,
        Fixed,
        Pregame,
        Loading,
        Movie,
        CharGen,
        PartyPicker,
    ]
};

/// `Audio::ShouldPlayMovementSound` 0x007C4A80: a size other than Medium or Small (0x007C4A96's `JNZ` to answer 1)
/// plays whatever the model level and the mode.
#[test]
fn a_creature_neither_medium_nor_small_always_plays_its_movement_sounds() {
    for size in ["Large", "Huge", ""] {
        for level in [
            crate::rendering::model_lod_level::NO_MODEL_LEVEL,
            0,
            1,
            2,
            MOVEMENT_SOUND_QUIET_LEVEL,
        ] {
            for mode in ALL_MODES {
                assert!(should_play_movement_sound(size, level, mode), "{size} {level} {mode:?}");
            }
        }
    }
}

/// 0x007C4AA3: a Medium or Small creature at any model level but 3, no model's -1 too, plays in every mode.
#[test]
fn a_medium_or_small_creature_off_the_quiet_level_always_plays() {
    for size in ["Medium", "Small"] {
        for level in [
            crate::rendering::model_lod_level::NO_MODEL_LEVEL,
            0,
            1,
            2,
            MOVEMENT_SOUND_QUIET_LEVEL + 1,
        ] {
            for mode in ALL_MODES {
                assert!(should_play_movement_sound(size, level, mode), "{size} {level} {mode:?}");
            }
        }
    }
}

/// 0x007C4AB7 and 0x007C4AC7: at level 3 a Medium or Small creature plays only in a cutscene (5) or a conversation
/// (4); every other mode, `GM_INVALID` included, answers false (0x007C4ACC).
#[test]
fn a_far_medium_or_small_creature_plays_only_in_dialogue_and_cutscenes() {
    use GameMode::{Cutscene, Dialog};
    for size in ["Medium", "Small"] {
        for mode in ALL_MODES {
            assert_eq!(
                should_play_movement_sound(size, MOVEMENT_SOUND_QUIET_LEVEL, mode),
                matches!(mode, Dialog | Cutscene),
                "{size} {mode:?}"
            );
        }
    }
}

/// The level is slot 0x64's answer, `GetModelLodLevel` (0x00695DE0): the level the world records the model drawn at
/// (`World::get_model_lod_level`), -1 for a creature with no model, which then plays.
#[test]
fn the_quiet_level_is_the_level_the_model_is_drawn_at() {
    let mut w = World::default();
    let far = w.add(ObjectType::Creature, "far", "far", 0, Vec3::ZERO);
    let near = w.add(ObjectType::Creature, "near", "near", 0, Vec3::ZERO);
    let bare = w.add(ObjectType::Creature, "bare", "bare", 0, Vec3::ZERO);
    w.insert_model_level(far, MOVEMENT_SOUND_QUIET_LEVEL);
    w.insert_model_level(near, 2);
    let plays = |c| should_play_movement_sound("Medium", w.get_model_lod_level(c), GameMode::Explore);
    assert!(!plays(far));
    assert!(plays(near));
    assert!(plays(bare));
}

/// The creature's effects: one valid effect with these flags.
fn with_flags(w: &mut World, id: u32, flags: i32) {
    *w.effects_mut(id).unwrap() = vec![EffectData {
        flags,
        ..EffectData::default()
    }]
    .into();
}

/// The two effect groups after `RefreshInputEffectGroups` on the creature: (input, movement).
fn groups(w: &World, data: Option<&dyn crate::world::game::Data>, id: u32, modes: &mut InputModes) -> (bool, bool) {
    refresh_input_effect_groups(w, data.unwrap_or(&crate::game::NO_TABLES), id, modes);
    (
        modes.is_pushed(Group::EffectDisableInput),
        modes.is_pushed(Group::EffectDisableMovement),
    )
}

/// `RefreshInputEffectGroups` (0x0069F200) by the creature's flags:
/// - 0x0069F24A, 0x0069F281: both groups are popped before the flags are read; no flag leaves both off, though they
///   were pushed before;
/// - 0x0069F29D `TEST BL, BL; JNS`, the push at 0x0069F2C3: EFFECT_FLAG_DISABLE_INPUT pushes the input group alone;
/// - 0x0069F2D5 `TEST BL, 0x1`, the push at 0x0069F2FC: EFFECT_FLAG_DISABLE_MOVEMENT pushes the movement group
///   alone;
/// - both flags push both groups; the other flags push neither.
#[test]
fn refresh_input_effect_groups_0x0069f200_pushes_each_group_by_its_flag() {
    let both = FLAG_DISABLE_INPUT | FLAG_MOVEMENT_DISABLED;
    for (flags, pushed_before, pushed) in [
        (0, true, (false, false)),
        (FLAG_DISABLE_INPUT, false, (true, false)),
        (FLAG_MOVEMENT_DISABLED, false, (false, true)),
        (both, false, (true, true)),
        (!both, false, (false, false)),
    ] {
        let (mut w, c) = setup();
        with_flags(&mut w, c, flags);
        let mut modes = InputModes::default();
        if pushed_before {
            modes.push(Group::EffectDisableInput);
            modes.push(Group::EffectDisableMovement);
        }
        assert_eq!(groups(&w, None, c, &mut modes), pushed, "flags {flags:#x}");
    }
}

/// apr_base's `DefaultEffectFlags` for every appearance.
fn default_flags(flags: i32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().int(
        crate::TABLE_APPEARANCE,
        "DefaultEffectFlags",
        crate::test_support::ANY,
        flags,
    )
}

/// 0x0069F296 `GetEffectsFlags` (0x00A64740): the appearance's default flags count with the effects' own, and an
/// invalid effect's do not.
#[test]
fn refresh_input_effect_groups_0x0069f200_reads_the_appearance_default_flags_and_valid_effects() {
    let (mut w, c) = setup();
    with_flags(&mut w, c, FLAG_MOVEMENT_DISABLED);
    let data = default_flags(FLAG_DISABLE_INPUT);
    assert_eq!(groups(&w, Some(&data), c, &mut InputModes::default()), (true, true));
    w.effects_mut(c).unwrap()[0].invalid = true;
    assert_eq!(groups(&w, None, c, &mut InputModes::default()), (false, false));
}

/// 0x0069F24A, 0x0069F281: a refresh for another creature replaces the groups by its flags: what the first pushed
/// and the second has not is taken off.
#[test]
fn refresh_input_effect_groups_0x0069f200_a_later_refresh_replaces_the_groups() {
    let (mut w, c) = setup();
    let hero = w.hero();
    with_flags(&mut w, c, FLAG_DISABLE_INPUT | FLAG_MOVEMENT_DISABLED);
    with_flags(&mut w, hero, FLAG_MOVEMENT_DISABLED);
    let mut modes = InputModes::default();
    assert_eq!(groups(&w, None, c, &mut modes), (true, true));
    assert_eq!(groups(&w, None, hero, &mut modes), (false, true));
}

/// `CCCreature::RefreshInputEffectGroups` (0x0069F200) runs on events, not each frame: from `SetSelection`
/// (0x006368F0) for the creature it selected, and from `RefreshPoolMemberState` (0x006BBCB0, 0x006BBDCB) only for
/// the controlled creature, while its effects are dirty.
#[test]
fn refresh_input_effect_groups_0x0069f200_is_asked_on_a_selection_and_a_controlled_refresh() {
    let (mut w, other) = setup();
    let hero = w.hero();
    take_input_group_refreshes(&mut w);
    // Nobody controlled (-1): the pool member's refresh does not ask.
    w.party_state_mut().selection.put(&[]);
    mark_effects_dirty(&mut w, hero);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert!(take_input_group_refreshes(&mut w).is_empty());
    // The selection of the hero asks for it, once; the same selection again does not.
    assert!(crate::game::party::selection::set_selection(&mut w, hero, false));
    assert!(!crate::game::party::selection::set_selection(&mut w, hero, false));
    assert_eq!(take_input_group_refreshes(&mut w), [hero]);
    // The controlled creature's refresh asks (dirty only); another creature's does not.
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert!(take_input_group_refreshes(&mut w).is_empty(), "not dirty: nothing");
    mark_effects_dirty(&mut w, hero);
    mark_effects_dirty(&mut w, other);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, other);
    refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, hero);
    assert_eq!(take_input_group_refreshes(&mut w), [hero]);
    // A selection of no creature (-1) asks nothing: the groups stay as they were.
    crate::game::party::selection::set_selection(&mut w, OBJECT_INVALID, false);
    assert!(take_input_group_refreshes(&mut w).is_empty());
}

/// `BuildFootDownSoundKey` (0x006AAAA0), by who asks, the appearance and the gait:
/// - 0x006AAB15: the controlled creature of appearance 12 with its gait above 0 builds no key;
/// - 0x006AAB15 not taken for a gait of 0 or below: the key is built;
/// - an unordered compare sets C0 and C2: the parity is even and 0x006AAB15's `JNP` is not taken, so a NaN gait
///   builds it;
/// - `JZ` 0x006AAAF6: a creature not controlled builds the key, whatever its appearance or gait;
/// - `JNZ` 0x006AAB06: the controlled creature of another appearance builds the key, whatever its gait.
#[test]
fn build_foot_down_sound_key_refuses_the_controlled_appearance_12_while_the_gait_is_up() {
    const SILENT: i32 = FOOT_DOWN_SILENT_APPEARANCE;
    for (controlled, appearance, gait, built) in [
        (true, SILENT, 0.1, false),
        (true, SILENT, 1.0, false),
        (true, SILENT, 0.0, true),
        (true, SILENT, -0.5, true),
        (true, SILENT, f32::NAN, true),
        (false, SILENT, 0.5, true),
        (false, 3, 1.0, true),
        (true, 13, 0.5, true),
        (true, 0, 1.0, true),
    ] {
        let case = format!("controlled {controlled}, appearance {appearance}, gait {gait}");
        assert_eq!(build_foot_down_sound_key(controlled, appearance, gait), built, "{case}");
    }
}

/// `IsControlled` (0x006A7D30) is the party's controlled creature: a member under control is refused, the hero not
/// under control is not.
#[test]
fn build_foot_down_sound_key_asks_of_the_controlled_creature_not_the_hero() {
    let mut w = World::default();
    let hero = w.hero();
    let member = w.add(ObjectType::Creature, "m", "m", 1, Vec3::ZERO);
    w.party_state_mut().selection.put(&[member]);
    let controlled = crate::game::party::selection::controlled(w.party_state());
    assert!(!build_foot_down_sound_key(
        member == controlled,
        FOOT_DOWN_SILENT_APPEARANCE,
        0.5
    ));
    assert!(build_foot_down_sound_key(
        hero == controlled,
        FOOT_DOWN_SILENT_APPEARANCE,
        0.5
    ));
}

/// `UpdateMovementSoundState` (0x006AD8F0): states 0 and 3 store 0 (0x006AD94A), whatever the gait and the frame.
#[test]
fn update_movement_sound_state_0x006ad8f0_zeroes_the_gait_standing_or_stopping() {
    for state in [0, 3] {
        for gait in [0.0, 0.5, 1.0, -0.25, f32::NAN] {
            assert_eq!(
                movement_sound_gait(state, gait, 0.25),
                0.0,
                "state {state}, gait {gait}"
            );
        }
    }
}

/// 0x006AD91B: states 1 and 4 take the frame's seconds off the gait and keep a result of 0 or more, 0 itself
/// included.
#[test]
fn update_movement_sound_state_0x006ad8f0_walking_or_turning_runs_the_gait_down() {
    for state in [1, 4] {
        assert_eq!(movement_sound_gait(state, 0.75, 0.25), 0.5, "state {state}");
        assert_eq!(movement_sound_gait(state, 0.25, 0.25), 0.0, "state {state}: 0 is kept");
        assert_eq!(
            movement_sound_gait(state, 0.5, 0.0),
            0.5,
            "state {state}: no time, no change"
        );
    }
}

/// 0x006AD93B: in states 1 and 4 a result below 0 (C0 and C3 clear, the `JNZ` not taken) is stored as 0 at
/// 0x006AD940; a NaN result sets C0, C2 and C3, the `JNZ` is taken and the NaN stored at 0x006AD92D is kept.
#[test]
fn update_movement_sound_state_0x006ad8f0_walking_or_turning_floors_the_gait_at_0_but_keeps_a_nan() {
    for state in [1, 4] {
        assert_eq!(movement_sound_gait(state, 0.25, 0.75), 0.0, "state {state}");
        assert_eq!(
            movement_sound_gait(state, -1.0, 0.0),
            0.0,
            "state {state}: a negative gait too"
        );
        assert!(movement_sound_gait(state, f32::NAN, 0.25).is_nan(), "state {state}");
        assert!(movement_sound_gait(state, 0.5, f32::NAN).is_nan(), "state {state}");
    }
}

/// 0x006AD956: state 2 adds the frame's seconds to the gait and keeps a sum of at most 1, 1 itself included.
#[test]
fn update_movement_sound_state_0x006ad8f0_running_builds_the_gait_up() {
    assert_eq!(movement_sound_gait(2, 0.25, 0.25), 0.5);
    assert_eq!(movement_sound_gait(2, 0.75, 0.25), 1.0, "1 is kept");
    assert_eq!(movement_sound_gait(2, 0.0, 0.5), 0.5);
}

/// 0x006AD976: state 2 stores 1 for a sum strictly above 1 (C0 alone set, `JNP` taken); a NaN sum (C0, C2 and C3
/// set, the parity even) is kept.
#[test]
fn update_movement_sound_state_0x006ad8f0_running_caps_the_gait_at_1_but_keeps_a_nan() {
    assert_eq!(movement_sound_gait(2, 0.75, 0.5), 1.0);
    assert_eq!(movement_sound_gait(2, 2.0, 0.0), 1.0, "a gait above 1 too");
    assert!(movement_sound_gait(2, f32::NAN, 0.25).is_nan());
    assert!(movement_sound_gait(2, 0.5, f32::NAN).is_nan());
}

/// 0x006AD912: a state byte above 4 skips the switch and leaves the gait, a NaN or one out of 0 to 1 included.
#[test]
fn update_movement_sound_state_0x006ad8f0_leaves_the_gait_for_a_state_above_4() {
    for state in [5, 7, 255] {
        assert_eq!(movement_sound_gait(state, 0.5, 0.25), 0.5, "state {state}");
        assert_eq!(movement_sound_gait(state, 1.5, 0.25), 1.5, "state {state}");
    }
}

/// 0x006AD90C: the case is the state's low byte, the controller's states 0 to 4 as
/// `MovementController::sound_state` gives them: an idle creature with no way to go 0, a walk 1, a run 2, a stop 3,
/// a standing turn 4.
#[test]
fn update_movement_sound_state_0x006ad8f0_reads_the_controllers_state_byte() {
    use crate::ai::movement::Motion;
    use crate::ai::movement::movement_controller::MovementController;
    let gait_of = |motion: Motion, running: bool| {
        let w = MovementController::<()> {
            motion,
            running,
            path: vec![Vec3::ZERO, Vec3::X],
            next: if motion == Motion::Idle { 2 } else { 1 },
            ..Default::default()
        };
        movement_sound_gait(w.sound_state(), 0.5, 0.25)
    };
    assert_eq!(gait_of(Motion::Idle, false), 0.0);
    assert_eq!(gait_of(Motion::Moving, false), 0.25);
    assert_eq!(gait_of(Motion::Moving, true), 0.75);
    assert_eq!(gait_of(Motion::Stopping, true), 0.0);
    assert_eq!(gait_of(Motion::Turning, false), 0.25);
}

/// The gait is carried from one update to the next (+0x954 is the creature's): a run builds it to 1 over updates, a
/// walk runs it back down to 0, a stop drops it at once.
#[test]
fn update_movement_sound_state_0x006ad8f0_carries_the_gait_across_updates() {
    let mut gait = 0.0;
    let mut seen = Vec::new();
    for _ in 0..5 {
        gait = movement_sound_gait(2, gait, 0.25);
        seen.push(gait);
    }
    assert_eq!(seen, [0.25, 0.5, 0.75, 1.0, 1.0]);
    gait = movement_sound_gait(1, gait, 0.5);
    assert_eq!(gait, 0.5);
    gait = movement_sound_gait(4, gait, 0.75);
    assert_eq!(gait, 0.0);
    gait = movement_sound_gait(2, gait, 0.5);
    assert_eq!(movement_sound_gait(3, gait, 0.0), 0.0);
}

/// ambient_anim_patterns with one row: pattern 5's `Action0`.
fn action0(value: f32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().float(TABLE_AMBIENT, "Action0", 5, value)
}

/// A creature with these ambient locals.
fn ambient_creature(state: i32, pattern: i32) -> (World, u32) {
    let (mut w, c) = setup();
    let o = w.script_state_mut(c).unwrap();
    o.locals.ints.insert("AMBIENT_SYSTEM_STATE".into(), state);
    o.locals.ints.insert("AMBIENT_ANIM_PATTERN".into(), pattern);
    (w, c)
}

/// `ChooseAmbientIdle` on a creature, every row looping.
fn idle_of(w: &World, data: &crate::test_support::TableRows, c: u32) -> Option<i32> {
    ambient_idle_row(w, data, c, &|_| true, &|r| r + 1)
}

/// 0x006A2701 `TEST AL, 0x1` and 0x006A2709 `TEST AL, 0x2`: ENABLED and SPAWNSTART both, or no idle.
#[test]
fn choose_ambient_idle_0x006a26d0_needs_enabled_and_spawnstart() {
    let data = action0(800.0);
    for (state, idle) in [
        (0, None),
        (AMBIENT_ENABLED, None),
        (AMBIENT_SPAWNSTART, None),
        (AMBIENT_ENABLED | AMBIENT_SPAWNSTART, Some(800)),
    ] {
        let (w, c) = ambient_creature(state, 5);
        assert_eq!(idle_of(&w, &data, c), idle, "state {state:#x}");
    }
}

/// 0x006A272F `TEST EAX, EAX; JLE`: a pattern of 0 or below gives no idle.
#[test]
fn choose_ambient_idle_0x006a26d0_needs_a_pattern_above_0() {
    let data = action0(800.0);
    for pattern in [0, -5] {
        let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, pattern);
        assert_eq!(idle_of(&w, &data, c), None, "pattern {pattern}");
    }
}

/// 0x006A2748 (table 0xAA, `Action0`), 0x006A2752 `CMP AL, 1; JNZ`, 0x006A275A `_ftol2_sse`: the pattern's row,
/// truncated toward zero; a pattern with no row gives no idle.
#[test]
fn choose_ambient_idle_0x006a26d0_reads_action0_truncated() {
    let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
    assert_eq!(idle_of(&w, &action0(800.9), c), Some(800));
    let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 6);
    assert_eq!(idle_of(&w, &action0(800.0), c), None);
}

/// 0x006A2761 `TEST ESI, ESI; JL`: a negative row gives no idle, before any loop test or TransitionTo; -0.5
/// truncates toward zero to 0, not negative, and the walk runs from it.
#[test]
fn choose_ambient_idle_0x006a26d0_a_negative_row_gives_none() {
    let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
    let loops = |_: i32| -> bool { panic!("a negative row is not tested") };
    let next = |_: i32| -> i32 { panic!("a negative row is not followed") };
    assert_eq!(ambient_idle_row(&w, &action0(-1.0), c, &loops, &next), None);
    assert_eq!(
        ambient_idle_row(&w, &action0(-0.5), c, &|r| r == 1, &|r| r + 1),
        Some(1)
    );
}

/// 0x006A276B `IsAnimationLooping`, `JNZ 0x006A2793`: a looping row is set as it is, TransitionTo not asked.
#[test]
fn choose_ambient_idle_0x006a26d0_a_looping_row_is_set_as_it_is() {
    let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
    let next = |_: i32| -> i32 { panic!("TransitionTo asked of a looping row") };
    assert_eq!(
        ambient_idle_row(&w, &action0(800.0), c, &|r| r == 800, &next),
        Some(800)
    );
}

/// 0x006A2774 `CMP EDI, 5; JGE`: TransitionTo is followed to the first looping row, five steps at most; with none
/// looping the row after the fifth step is set.
#[test]
fn choose_ambient_idle_0x006a26d0_follows_transition_to_five_steps_at_most() {
    let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
    let next = |r: i32| r + 1;
    let data = action0(800.0);
    assert_eq!(ambient_idle_row(&w, &data, c, &|r| r == 802, &next), Some(802));
    assert_eq!(ambient_idle_row(&w, &data, c, &|r| r == 805, &next), Some(805));
    assert_eq!(
        ambient_idle_row(&w, &data, c, &|r| r == 806, &next),
        Some(805),
        "five steps, no sixth"
    );
    assert_eq!(ambient_idle_row(&w, &data, c, &|_| false, &next), Some(805));
}

/// 0x006A2793 `TEST ESI, ESI; JZ`: a row of 0 at the end is not set.
#[test]
fn choose_ambient_idle_0x006a26d0_a_final_row_of_0_is_not_set() {
    let (w, c) = ambient_creature(AMBIENT_ENABLED | AMBIENT_SPAWNSTART, 5);
    assert_eq!(ambient_idle_row(&w, &action0(800.0), c, &|r| r == 0, &|_| 0), None);
    assert_eq!(idle_of(&w, &action0(0.0), c), None);
}

/// Scripts that have none and record each one asked for, to see a script run at once.
#[derive(Default)]
struct Asked(Vec<String>);
impl crate::scripting::events::Scripts for Asked {
    fn load(&mut self, name: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
        self.0.push(name.into());
        None
    }
}

fn member(w: &mut World, at: Vec3) -> u32 {
    let area = w.place(w.hero()).unwrap().area;
    let m = w.add(ObjectType::Creature, "m", "", area, at);
    set_follower_state(w, m, 1);
    m
}

/// The ambient branch of `CCCreature::Update` (0x006BE5A0-0x006BE6D7): only a creature outside the party with the
/// system enabled counts its clock, so one enabled later does not fire at once; past 3000 ms, strictly,
/// AMBIENT_CONTINUE runs on its script at once (`RunEventScript`), not through the queue. Branches: 0x006BE5EC
/// (enabled), 0x006BE616 (past 3000), 0x006BE627 (RUNNING), 0x006BE5C2 (in the party), 0x006BE6CB (run at once).
#[test]
fn the_ambient_clock_counts_only_while_enabled_and_its_event_runs_at_once() {
    /// Fixture: one update's milliseconds.
    const TICK_MS: f32 = 1000.0;

    let (mut w, c) = setup();
    w.script_state_mut(c).unwrap().script = "amb".into();
    // The turn runs the branch only where its ambient flag is set (`Turn::ambient`).
    let tick = |w: &mut World| {
        let mut asked = Asked::default();
        let mut done = crate::scripting::events::Dispatched::default();
        if ambient_branch(w, c) {
            ambient(w, &mut asked, &crate::game::NO_TABLES, c, TICK_MS, &mut done);
        }
        asked.0
    };
    for _ in 0..5 {
        assert!(tick(&mut w).is_empty());
    }
    let enable = |w: &mut World, state: i32| {
        w.script_state_mut(c)
            .unwrap()
            .locals
            .ints
            .insert("AMBIENT_SYSTEM_STATE".into(), state);
    };
    enable(&mut w, AMBIENT_ENABLED);
    for _ in 0..3 {
        assert!(tick(&mut w).is_empty(), "3000 ms is not past the period");
    }
    let queued = w.queue_len();
    assert_eq!(tick(&mut w), ["amb"]);
    assert_eq!(w.queue_len(), queued, "run at once, not queued");
    // RUNNING (0x40): the clock goes round and nothing is sent.
    enable(&mut w, AMBIENT_ENABLED | AMBIENT_RUNNING);
    for _ in 0..8 {
        assert!(tick(&mut w).is_empty());
    }
    // A party member takes no ambient branch.
    enable(&mut w, AMBIENT_ENABLED);
    set_follower_state(&mut w, c, 1);
    assert!(!ambient_branch(&w, c));
}

/// A party of the hero, far off, then members at these places, joined in this order.
fn party_at(w: &mut World, places: &[Vec3]) -> Vec<u32> {
    let hero = w.hero();
    w.place_mut(hero).unwrap().position = Vec3::new(1000.0, 1000.0, 0.0);
    places.iter().map(|&p| member(w, p)).collect()
}

/// 0x00630138, 0x006301CC: the active list is walked from its first index; the first member within range is the one
/// answered, though a later one is nearer.
#[test]
fn find_member_within_range_2d_0x00630120_answers_the_first_in_party_order() {
    let (mut w, _) = setup();
    let m = party_at(&mut w, &[Vec3::new(40.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)]);
    assert_eq!(
        member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED),
        Some(m[0])
    );
    // `SetPartyLeader` moves the second to the head of the list, before the first.
    crate::game::party::membership::for_script_set_party_leader(&mut w, m[1]);
    assert_eq!(
        member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED),
        Some(m[1])
    );
}

/// 0x006301A2-0x006301B6: the distance is x and y alone; a member far above the place is within range.
#[test]
fn find_member_within_range_2d_0x00630120_the_height_does_not_count() {
    let (mut w, _) = setup();
    let m = party_at(&mut w, &[Vec3::new(30.0, 30.0, 1000.0)]);
    assert_eq!(
        member_within_range_2d(&w, Vec3::new(0.0, 0.0, -500.0), AMBIENT_RANGE_SQUARED),
        Some(m[0])
    );
}

/// 0x006301C0 `FCOMPP; TEST AH, 0x41; JZ`: only a sum strictly below the range is within; a member exactly at it is
/// passed over for the next.
#[test]
fn find_member_within_range_2d_0x00630120_the_range_is_strict() {
    let (mut w, _) = setup();
    let m = party_at(&mut w, &[Vec3::new(30.0, 40.0, 0.0), Vec3::new(0.0, 49.0, 0.0)]);
    assert_eq!(
        member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED),
        Some(m[1])
    );
}

/// 0x0063021E-0x0063022A: with no member within range the answer is none (0xFFFFFFFF, false).
#[test]
fn find_member_within_range_2d_0x00630120_answers_none_with_no_member_near() {
    let (mut w, _) = setup();
    party_at(&mut w, &[Vec3::new(60.0, 0.0, 0.0), Vec3::new(0.0, -51.0, 0.0)]);
    assert_eq!(member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED), None);
}

/// 0x00630187-0x006301CA: the distance is the only test; a dead member in another area is still found.
#[test]
fn find_member_within_range_2d_0x00630120_any_area_alive_or_dead() {
    let (mut w, _) = setup();
    let m = party_at(&mut w, &[Vec3::new(10.0, 0.0, 0.0)]);
    let other = w.module();
    w.put_in_area(m[0], other);
    w.set_dead_for_test(m[0], true);
    assert_eq!(
        member_within_range_2d(&w, Vec3::ZERO, AMBIENT_RANGE_SQUARED),
        Some(m[0])
    );
}

/// The per-creature phases run in the world pass's order (`World_Update` 0x0064B010, levels 4 to 0): what they
/// queue, a heartbeat here, comes from the controlled creature first, then the party, then the rest, and the same
/// each run.
#[test]
fn the_updates_events_are_queued_in_the_pass_order() {
    let mut w = World::default();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
    let m = member(&mut w, Vec3::ZERO);
    crate::game::party::selection::restore_selected(&mut w, hero, hero);
    crate::ai::ai_level::update_all_ai_levels(&mut w);
    for c in [hero, stranger, m] {
        w.creature_data_mut(c).heartbeat = Some(0.5);
    }
    crate::ai::ai_slice::run_pass(&mut w, 16.0, false, &mut |_, _| {});
    crate::ai::ai_slice::run_pass(&mut w, 1000.0, false, &mut |w, id| {
        refresh_party_byte(w, id);
        check_roam_distance(w, id, 1000.0);
        heartbeat(w, id, 1000.0);
    });
    let from: Vec<u32> = w.take_due_events_for_test().iter().map(|e| e.creator).collect();
    assert_eq!(from, [hero, m, stranger]);
}

#[test]
fn no_pass_update_events_follow_object_ids_despite_ecs_insertion_order() {
    let mut w = World::default();
    let area = w.place(w.hero()).unwrap().area;
    for id in [900, 300, 700] {
        assert_eq!(w.add_as(Some(id), ObjectType::Creature, "", "", area, Vec3::ZERO), id);
        w.creature_data_mut(id).heartbeat = Some(0.5);
    }
    assert!(!w.slice().has_pass());
    for _ in 0..2 {
        raise_update_events(&mut w, 1000.0);
        let from: Vec<_> = w.take_due_events_for_test().iter().map(|event| event.creator).collect();
        assert_eq!(from, [300, 700, 900]);
    }
}

/// The party byte (+0xC95) is the statue block's: a statue keeps what it had when it became one.
#[test]
fn the_party_byte_is_made_in_the_statue_block_and_kept_by_a_statue() {
    let (mut w, c) = setup();
    let escort = member(&mut w, Vec3::ZERO);
    set_follower_state(&mut w, escort, 0);
    crate::game::party::membership::add_non_party_follower(
        &mut crate::scripting::delivery::functions(&mut w).game,
        escort,
    );
    raise_update_events(&mut w, 16.0);
    assert!(party_byte(&w, escort) && !party_byte(&w, c));
    w.creature_data_mut(c).statue.is_statue = true;
    set_follower_state(&mut w, c, 1);
    raise_update_events(&mut w, 16.0);
    assert!(!party_byte(&w, c), "a statue's byte is not made again");
}

/// `CCCreature::InPartyByte` (0x0069F140, `MOV AL, byte ptr [ECX + 0xc95]`): the byte as the update last made it,
/// not the party as it is: a member that joined reads clear until its update, one that left reads set until its
/// next.
#[test]
fn in_party_byte_0x0069f140_answers_the_kept_byte_not_the_party_now() {
    let (mut w, _) = setup();
    let m = member(&mut w, Vec3::ZERO);
    assert!(in_party(&w, m));
    assert!(!party_byte(&w, m), "joined, not yet updated");
    raise_update_events(&mut w, 16.0);
    assert!(party_byte(&w, m));
    set_follower_state(&mut w, m, 0);
    assert!(!in_party(&w, m));
    assert!(party_byte(&w, m), "left, not yet updated");
    raise_update_events(&mut w, 16.0);
    assert!(!party_byte(&w, m));
}

/// `CCCreature::InPartyByte` (0x0069F140): a load and a return, nothing written: asking a member's byte before its
/// update does not make it.
#[test]
fn in_party_byte_0x0069f140_writes_nothing() {
    let (mut w, _) = setup();
    let m = member(&mut w, Vec3::ZERO);
    assert!(!party_byte(&w, m));
    assert!(!party_byte(&w, m));
    assert!(!w.creature_data(m).timers.party_byte);
}

#[test]
fn box_selection_replaces_the_previous_controllers_effect_input_groups() {
    use crate::game::party::selection::{controlled, set_selection, set_selection_list};
    use crate::input::tables::NumberedInput::MoveCharacterForward;
    let (mut w, other) = setup();
    let hero = w.hero();
    w.enter_mode(GameMode::Explore);
    for id in [hero, other] {
        set_follower_state(&mut w, id, crate::game::party::membership::ACTIVE);
    }
    set_selection(&mut w, hero, false);
    with_flags(&mut w, hero, FLAG_DISABLE_INPUT | FLAG_MOVEMENT_DISABLED);
    for id in [hero, other] {
        mark_effects_dirty(&mut w, id);
        refresh_pool_member_state(&mut w, &crate::game::NO_TABLES, id);
    }
    w.refresh_input_effect_groups(&crate::game::NO_TABLES);
    assert!(w.input().modes.is_pushed(Group::EffectDisableMovement));
    assert!(!w.input().modes.allows_input(MoveCharacterForward));
    assert!(set_selection_list(&mut w, &[other], true));
    assert_eq!(controlled(w.party_state()), other);
    w.refresh_input_effect_groups(&crate::game::NO_TABLES);
    let modes = &w.input().modes;
    assert!(!modes.is_pushed(Group::EffectDisableInput));
    assert!(!modes.is_pushed(Group::EffectDisableMovement));
    assert!(modes.allows_input(MoveCharacterForward));
}
