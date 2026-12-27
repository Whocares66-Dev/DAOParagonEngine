//! A creature's regions (its list +0xBA8, area effects and triggers alike: `GetAreasOfEffectAffecting` 0x0073EFE0,
//! `UpdateTriggerSet` 0x006AE100, `RefreshTriggerMembership` 0x006B2F70), the events a region is given
//! (`RaiseEnterOrExitEvent` 0x00698850), and the area effects a creature carries (`MoveLinkedObjects` 0x006969F0,
//! `ReattachAreasOfEffect` 0x006B3070, `ReattachToOwner` 0x007E5D80).

use super::*;
use crate::game::combat::aoe::{
    attach_to_object, enter_regions, leave_areas_of_effect, move_linked_objects, owned_areas_of_effect,
    refresh_trigger_membership, regions_at, scan_area_of_effect,
};
use crate::game::combat::contract_support::Listing::*;
use crate::scripting::commands::names::{
    GET_CREATURES_IN_AOE, IS_IN_TRIGGER, SET_CREATURE_PROPERTY, SET_OBJECT_ACTIVE, SET_POSITION,
};
use crate::world::resources::SyncRequests;

/// The world of a living creature at `at`, a sphere area effect of radius 1 at the origin and a walked square trigger,
/// in one area: (world, area, creature, trigger, area effect).
fn affecting(at: Vec3) -> (World, u32, u32, u32, u32) {
    let (mut w, area) = scan_world();
    let c = joined_at(&mut w, ObjectType::Creature, area, at);
    let trigger = square_trigger(&mut w, area);
    let aoe = sphere_at(&mut w, area, 0.0, 1.0);
    (w, area, c, trigger, aoe)
}

/// The events queued to the regions, taken in order: (the region, kind).
fn told(w: &mut World) -> Vec<(u32, i32)> {
    crossings(w).into_iter().map(|(to, kind, _)| (to, kind)).collect()
}

/// Whenever a creature's regions are sought, the creature shall answer, each once in the order they entered the area,
/// its area's area effects and walked triggers whose shape holds its position. [GetAreasOfEffectAffecting 0x0073EFE0:
/// 0x0073F033, 0x0073F073, 0x0073F084; CCTrigger 0x00799130]
#[test]
fn a_creatures_regions_are_those_holding_its_position() {
    #[derive(Clone, Copy)]
    enum Also {
        Nothing,
        /// A sphere and a trigger over the same place in another area.
        OtherArea,
        /// The area effect destroyed.
        Gone,
        /// The creature dead.
        Dead,
    }
    // (case, the creature's place, what else, the area effect found, the trigger found)
    let v = Vec3::new;
    #[rustfmt::skip]
    let cases: [(&str, Vec3, Also, bool, bool); 8] = [
        ("within the sphere and the outline: both", v(0.5, 0.0, 0.0), Also::Nothing, true, true),
        ("the sphere is 3-D: just above, inside", v(0.0, 0.0, 0.5), Also::Nothing, true, true),
        ("the sphere is 3-D: above its radius", v(0.0, 0.0, 2.0), Also::Nothing, false, true),
        ("the outline is x and y: far above", v(0.5, 0.0, 50.0), Also::Nothing, false, true),
        ("outside both: none", v(2.0, 0.0, 0.0), Also::Nothing, false, false),
        ("another area's regions are not its", v(0.5, 0.0, 0.0), Also::OtherArea, true, true),
        ("a region gone is passed over", v(0.5, 0.0, 0.0), Also::Gone, false, true),
        ("a dead creature is in none", v(0.5, 0.0, 0.0), Also::Dead, false, false),
    ];
    for (case, at, also, in_aoe, in_trigger) in cases {
        let (mut w, _, c, trigger, aoe) = affecting(at);
        match also {
            Also::Nothing => {}
            Also::OtherArea => {
                let (other, outline) = (
                    w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO),
                    w.trigger_outline(trigger).expect("the trigger walked").to_vec(),
                );
                sphere_at(&mut w, other, 0.0, 1.0);
                let far = w.add(ObjectType::Trigger, "g", "g", other, Vec3::ZERO);
                w.insert_trigger_outline(far, outline);
            }
            Also::Gone => {
                w.destroy(aoe);
            }
            Also::Dead => w.set_dead_for_test(c, true),
        }
        let mut want: Vec<u32> = [(in_trigger, trigger), (in_aoe, aoe)]
            .iter()
            .filter(|p| p.0)
            .map(|p| p.1)
            .collect();
        want.sort_unstable();
        assert_eq!(regions_at(&w, c), want, "{case}");
    }
}

/// When a creature's regions are set, the creature shall immediately queue EXIT to each region left, then ENTER to each
/// entered, and keep the new set only if one was raised. [UpdateTriggerSet 0x006AE100: 0x006AE120..0x006AE295;
/// RefreshTriggerMembership 0x006B2F70: `cmp al, 1` at 0x006B302D]
#[test]
fn a_regions_diff_tells_each_left_then_each_entered() {
    #[derive(Clone, Copy)]
    enum R {
        Trigger,
        Aoe,
        /// An id no object has.
        Gone,
    }
    // (case, the set before, the set given, in a conversation, the trigger's ENTER switched off, events, the set after)
    use R::{Aoe, Gone, Trigger};
    const BOTH: &[R] = &[R::Trigger, R::Aoe];
    const BOTH_ENTER: &[(R, i32)] = &[(R::Trigger, ENTER), (R::Aoe, ENTER)];
    #[rustfmt::skip]
    let cases: [(&str, &[R], &[R], bool, bool, &[(R, i32)], &[R]); 9] = [
        ("a region left: EXIT", &[Trigger], &[], false, false, &[(Trigger, EXIT)], &[]),
        ("regions entered: ENTER each", &[], BOTH, false, false, BOTH_ENTER, BOTH),
        ("EXIT before ENTER", &[Aoe], &[Trigger], false, false, &[(Aoe, EXIT), (Trigger, ENTER)], &[Trigger]),
        ("a region kept: nothing", &[Trigger], BOTH, false, false, &[(Aoe, ENTER)], BOTH),
        ("in conversation: an area effect's ENTER withheld", &[], BOTH, true, false, &[(Trigger, ENTER)], BOTH),
        ("a withheld ENTER alone: the set not kept", &[], &[Aoe], true, false, &[], &[]),
        ("a region gone: nothing, the set not kept", &[Gone], &[], false, false, &[], &[Gone]),
        ("a gone region entered: nothing", &[], &[Gone], false, false, &[], &[]),
        ("a switched-off ENTER counts as raised", &[], &[Trigger], false, true, &[], &[Trigger]),
    ];
    for (case, before, given, talking, off, events, after) in cases {
        let (mut w, _, c, trigger, aoe) = affecting(Vec3::ZERO);
        let id = |r: &R| match r {
            Trigger => trigger,
            Aoe => aoe,
            Gone => 0xDEAD,
        };
        w.creature_data_mut(c).regions = before.iter().map(id).collect();
        if talking {
            in_conversation(&mut w, &[c]);
        }
        if off {
            w.script_state_mut(trigger).unwrap().disabled_events.insert(ENTER);
        }
        enter_regions(&mut w, c, given.iter().map(id).collect());
        let want: Vec<(u32, i32)> = events.iter().map(|(r, k)| (id(r), *k)).collect();
        assert_eq!(told(&mut w), want, "{case}");
        assert_eq!(regions(&w, c), after.iter().map(id).collect::<Vec<_>>(), "{case}");
    }
    // The ENTER withheld in a conversation comes at the first diff after it.
    let (mut w, _, c, _, aoe) = affecting(Vec3::ZERO);
    let mode = w.game_mode_controller().mode();
    in_conversation(&mut w, &[c]);
    enter_regions(&mut w, c, vec![aoe]);
    w.game_mode_controller_mut().set_mode_for_test(mode);
    w.remove_frozen(c);
    enter_regions(&mut w, c, vec![aoe]);
    assert_eq!((told(&mut w), regions(&w, c)), (vec![(aoe, ENTER)], vec![aoe]));
    // A refresh finding none from none raises nothing; finding one keeps it and tells it.
    let (mut w, _, c, trigger, _) = affecting(xyz(2.0, 0.0, 0.0));
    refresh_trigger_membership(&mut w, c);
    assert!(told(&mut w).is_empty() && regions(&w, c).is_empty());
    w.place_mut(c).unwrap().position = xyz(0.5, 0.0, 50.0);
    refresh_trigger_membership(&mut w, c);
    assert_eq!((told(&mut w), regions(&w, c)), (vec![(trigger, ENTER)], vec![trigger]));
}

/// Improvement over the exe (0x006AE100): a trigger crossed during dialogue commits both the trigger and a co-located
/// aura into `+0xBA8`, withholding the aura's ENTER. Release delivers the withheld ENTER once if still inside, and
/// skips it if the creature already left before release.
#[test]
fn a_trigger_crossed_during_dialogue_does_not_swallow_the_auras_enter() {
    for leave_first in [false, true] {
        let (mut w, _, c, trigger, aoe) = affecting(Vec3::ZERO);
        in_conversation(&mut w, &[c]);
        enter_regions(&mut w, c, vec![trigger, aoe]);
        enter_regions(&mut w, c, vec![trigger, aoe]);
        assert_eq!(told(&mut w), [(trigger, ENTER)]);
        assert_eq!(regions(&w, c), [trigger, aoe]);
        if leave_first {
            enter_regions(&mut w, c, vec![trigger]);
            assert_eq!(told(&mut w), [(aoe, EXIT)]);
        }
        w.remove_frozen(c);
        w.remove_frozen(c);
        if leave_first {
            assert!(told(&mut w).is_empty());
        } else {
            assert_eq!(told(&mut w), [(aoe, ENTER)]);
            enter_regions(&mut w, c, vec![trigger, aoe]);
            assert!(told(&mut w).is_empty());
        }
    }
}

/// When a region's ENTER or EXIT is raised, the region's script shall get it with the creature as target, the region as
/// object 0, and the region's creator and ability. [RaiseEnterOrExitEvent 0x00698850; the area effect's 0x007E4A30, the
/// trigger's 0x00799850; the gate 0x00698490]
#[test]
fn a_regions_event_carries_the_creature_and_the_regions_creator() {
    // (case, the region a trigger (else an area effect), the area effect's creator a caster, the trigger inactive, its
    // EXIT switched off)
    #[rustfmt::skip]
    let cases: [(&str, bool, bool, bool, bool); 5] = [
        ("an area effect's: its creator and ability", false, true, false, false),
        ("an area effect's with no creator: none", false, false, false, false),
        ("a trigger's: the creature and 0", true, false, false, false),
        ("an inactive trigger's alike", true, false, true, false),
        ("a trigger with EXIT switched off: no EXIT", true, false, false, true),
    ];
    for (case, trigger_kind, caster, inactive, exit_off) in cases {
        let (mut w, area, c, trigger, aoe) = affecting(Vec3::ZERO);
        let k = w.add(ObjectType::Creature, "k", "k", area, xyz(30.0, 0.0, 0.0));
        if caster {
            let a = w.aoe_mut(aoe).unwrap();
            a.creator = k;
            a.ability = ABILITY;
        }
        w.activity_mut(trigger).unwrap().active = !inactive;
        if exit_off {
            w.script_state_mut(trigger).unwrap().disabled_events.insert(EXIT);
        }
        let region = if trigger_kind { trigger } else { aoe };
        let untouched = |w: &World| {
            w.place(aoe)
                .map(|place| (place.position, place.area, w.activity(aoe).unwrap().active))
        };
        let before = untouched(&w);
        enter_regions(&mut w, c, vec![region]);
        enter_regions(&mut w, c, Vec::new());
        let (creator, ability) = match (trigger_kind, caster) {
            (true, _) => (c, 0),
            (false, true) => (k, ABILITY),
            (false, false) => (OBJECT_INVALID, 0),
        };
        let mut want = vec![(region, ENTER, creator, c, vec![ability], vec![region])];
        if !exit_off {
            want.push((region, EXIT, creator, c, vec![ability], vec![region]));
        }
        let got: Vec<_> = queued_events(&mut w)
            .into_iter()
            .map(|(to, e)| {
                (
                    to,
                    e.kind,
                    e.creator,
                    e.target,
                    e.data.ints().to_vec(),
                    e.data.objects().to_vec(),
                )
            })
            .collect();
        assert_eq!(got, want, "{case}");
        assert_eq!(untouched(&w), before, "{case}: nothing else changes");
    }
}

/// What a script does to the creature in [`a_creatures_life_and_place_diff_its_regions_inside_the_call`].
#[derive(Clone, Copy, Debug)]
enum Act {
    /// SetPosition to (x, 0, 0).
    Position(f32),
    /// SetObjectActive.
    Active(i32),
    /// SetCreatureProperty of the current health.
    Health(f32),
}

/// When a script sets a creature's position, activity or health, the creature shall immediately diff its regions, so
/// IsInTrigger answers the new set and the EXIT or ENTER is queued. [OnPositionChanged 0x006B5EF0 at 0x006B610A;
/// SetActive 0x006B5D90 at 0x006B5E84; OnDeath 0x006B367D; the revive 0x006BC5E4; SetPosition 0x00695540 at 0x0069555E]
#[test]
fn a_creatures_life_and_place_diff_its_regions_inside_the_call() {
    use Act::{Active, Health, Position};
    /// A step: its case, the act, the creature in the trigger after it, and the trigger's events.
    type Step = (&'static str, Act, bool, &'static [i32]);
    const WALK: &[Step] = &[
        ("away from none: nothing", Position(6.0), false, &[]),
        ("onto the trigger: ENTER", Position(0.5), true, &[ENTER]),
        ("off it: EXIT", Position(5.0), false, &[EXIT]),
    ];
    #[rustfmt::skip]
    const STALE: &[Step] = &[
        ("to its own place: no diff, the stale set kept", Position(5.0), true, &[]),
        ("elsewhere: the stale set emptied", Position(6.0), false, &[EXIT]),
    ];
    const LIFE: &[Step] = &[
        ("made active where it stands: ENTER", Active(1), true, &[ENTER]),
        ("health to 0, dead: EXIT", Health(0.0), false, &[EXIT]),
        ("revived: ENTER", Health(5.0), true, &[ENTER]),
        ("made inactive: EXIT", Active(0), false, &[EXIT]),
    ];
    // (the creature's x, active at first, listed by the trigger at first with nothing raised for it, the steps)
    let runs = [
        (5.0, true, false, WALK),
        (5.0, true, true, STALE),
        (0.5, false, false, LIFE),
    ];
    for (x, active, stale, steps) in runs {
        let (mut w, area) = crate::test_support::world();
        let trigger = square_trigger(&mut w, area);
        let c = crate::test_support::creature(&mut w, area, 0, xyz(x, 0.0, 0.0));
        crate::test_support::set_health(&mut w, c, 10.0);
        w.activity_mut(c).unwrap().active = active;
        if stale {
            list_on(&mut w, c, trigger);
        }
        for &(case, act, after, events) in steps {
            act_on(&mut w, c, act);
            let is_in = crate::test_support::call(&mut w, c, IS_IN_TRIGGER, &[O(c), O(trigger)]) == [I(1)];
            assert_eq!(is_in, after, "{case}");
            let got: Vec<i32> = crate::test_support::events(&mut w)
                .into_iter()
                .filter(|e| e.0 == trigger)
                .map(|e| e.1)
                .collect();
            assert_eq!(got, *events, "{case}");
        }
    }
    // A creature in no area: nothing raised, no set kept.
    let (mut w, area) = crate::test_support::world();
    let trigger = square_trigger(&mut w, area);
    let c = crate::test_support::creature(&mut w, area, 0, xyz(0.5, 0.0, 0.0));
    w.put_in_area(c, OBJECT_INVALID);
    act_on(&mut w, c, Position(0.4));
    assert!(crate::test_support::events(&mut w).iter().all(|e| e.0 != trigger) && regions(&w, c).is_empty());
    // An area effect's alike, through the position slot: in, out, and a dead creature in none.
    let (mut w, area) = scan_world();
    let walker = creature_at(&mut w, area, 10.0);
    let mut e = aoe_effect(SPHERE_ROW);
    e.script.set_vectors(vec![Vec3::ZERO, Vec3::ZERO]);
    apply(&mut w, area, &mut e);
    let aoe = e.script.objects()[0];
    crossings(&mut w);
    // (case, the walker's x, dead, listed after, the events told)
    let walks = [
        ("into it: ENTER", 1.0, false, true, vec![(aoe, ENTER)]),
        ("out of it: EXIT", 10.0, false, false, vec![(aoe, EXIT)]),
        ("dead, into it: in none", 1.0, true, false, Vec::new()),
    ];
    for (case, x, dead, inside, events) in walks {
        w.set_dead_for_test(walker, dead);
        crate::world::placement::set_position(&mut w, &crate::game::NO_TABLES, walker, xyz(x, 0.0, 0.0), false);
        assert_eq!(listed(&w, walker, aoe), inside, "{case}");
        assert_eq!(told(&mut w), events, "{case}");
    }
}

/// The health property, properties.gda's row 7 (`PROPERTY_ATTRIBUTE_HEALTH`).
const PROPERTY_HEALTH: i32 = 7;

/// `act` done by a script on `c`.
fn act_on(w: &mut World, c: u32, act: Act) {
    match act {
        Act::Position(x) => {
            // SetPosition(c, (x, 0, 0), 0): the vector is three cells, z popped first.
            let cells = [O(c), Value::Float(0.0), Value::Float(0.0), Value::Float(x), I(0)];
            crate::test_support::call_counted(w, c, SET_POSITION, &cells, 3);
        }
        Act::Active(on) => {
            crate::test_support::call(w, c, SET_OBJECT_ACTIVE, &[O(c), I(on), I(0), I(0)]);
        }
        Act::Health(value) => {
            let current = crate::world::properties::CURRENT.number();
            crate::test_support::call(
                w,
                c,
                SET_CREATURE_PROPERTY,
                &[O(c), I(PROPERTY_HEALTH), Value::Float(value), I(current)],
            );
        }
    }
}

/// Open item 9: after a creature walks into or out of a region, the creature shall at the next update raise its ENTER
/// or EXIT on the region's script, IsInAOE and GetCreaturesInAOE answering the area effect's list. [UpdateTriggerSet
/// 0x006AE100; GetCreaturesInAOE 0x00672CC0, 0x007E5E60; IsInAOE 0x006AE2B0]
#[test]
fn a_walk_into_or_out_of_a_region_is_heard_at_the_next_update() {
    // The Dwarf Noble's floor plate (bdn200ip_floor_pad: EffectAreaOfEffect(10) on itself): made on the plate.
    let (mut w, area) = scan_world();
    let plate = plate_at(&mut w, area, xyz(10.0, 10.0, 0.0));
    let c = creature_at(&mut w, area, 0.0);
    assert!(
        apply_on(
            &mut w,
            plate,
            plate,
            PLATE_ROW,
            crate::game::effects::DURATION_TEMPORARY,
            30.0
        )
        .is_empty()
    );
    let aoe = the_aoe(&w).expect("an area effect made");
    let o = w.get(aoe).unwrap();
    let place = w.place(aoe).unwrap();
    let a = record(&w, aoe);
    assert_eq!(
        (place.area, place.position, o.tag.as_str()),
        (area, xyz(10.0, 10.0, 0.0), "AOE_PRESSURE_PLATE_SQR_DWF")
    );
    assert_eq!(
        (a.shape, a.width, a.length, a.creator, a.owner, a.stationary),
        (b'R', 1.5, 1.5, plate, plate, false)
    );
    let members = |w: &mut World| call(w, c, GET_CREATURES_IN_AOE, &[O(aoe)]);
    assert_eq!(members(&mut w), [Value::array(OBJECTS, Vec::new())]);
    assert_eq!(
        frame(&mut w, 16),
        printed(HEARTBEAT, plate, aoe, 0, aoe, WhileUnlisted),
        "the first update's heartbeat"
    );
    // (case, where it walks, what the plate's script ran, listed after)
    let v = Vec3::new;
    #[rustfmt::skip]
    let steps = [
        ("onto the plate: ENTER", v(10.5, 10.6, 0.1), printed(ENTER, plate, c, 0, aoe, WhileListed), true),
        ("standing on it: nothing", v(10.5, 10.6, 0.1), Vec::new(), true),
        ("off its edge: EXIT", v(10.8, 10.0, 0.0), printed(EXIT, plate, c, 0, aoe, WhileUnlisted), false),
        ("back on: ENTER", v(9.5, 9.5, 0.0), printed(ENTER, plate, c, 0, aoe, WhileListed), true),
    ];
    for (case, at, ran, inside) in steps {
        w.place_mut(c).unwrap().position = at;
        assert_eq!(frame(&mut w, 16), ran, "{case}");
        assert_eq!(is_in_aoe(&mut w, c, aoe), inside, "{case}");
        let want = if inside { vec![O(c)] } else { Vec::new() };
        assert_eq!(members(&mut w), [Value::array(OBJECTS, want)], "{case}");
    }
    // A trigger alike, whatever its activity; in a conversation an area effect's ENTER waits for its end.
    let (mut w, area) = scan_world();
    let trigger = square_trigger(&mut w, area);
    w.activity_mut(trigger).unwrap().active = false;
    let c = creature_at(&mut w, area, 5.0);
    let step = |w: &mut World| {
        crate::game::combat::aoe::creatures_moved(w);
        drain(w)
    };
    assert!(step(&mut w).is_empty());
    for (case, x, ran) in [
        (
            "onto the trigger: ENTER",
            0.5,
            printed(ENTER, c, c, 0, trigger, WhileListed),
        ),
        ("off it: EXIT", 2.0, printed(EXIT, c, c, 0, trigger, WhileUnlisted)),
        ("back: ENTER", 0.0, printed(ENTER, c, c, 0, trigger, WhileListed)),
    ] {
        w.place_mut(c).unwrap().position = xyz(x, 0.0, 0.0);
        assert_eq!(step(&mut w), ran, "{case}");
    }
    let aoe = sphere_at(&mut w, area, 0.0, 1.0);
    let mode = w.game_mode_controller().mode();
    in_conversation(&mut w, &[c]);
    assert!(step(&mut w).is_empty(), "in the conversation: no ENTER");
    assert!(!listed(&w, c, aoe) && listed(&w, c, trigger));
    w.game_mode_controller_mut().set_mode_for_test(mode);
    w.remove_frozen(c);
    assert_eq!(
        step(&mut w),
        printed(ENTER, OBJECT_INVALID, c, 0, aoe, WhileListed),
        "after it"
    );
    // Destroyed where it stands: EXIT to both.
    w.destroy(c);
    let mut want = printed(EXIT, c, c, 0, trigger, WhileUnlisted);
    want.extend(printed(EXIT, OBJECT_INVALID, c, 0, aoe, WhileUnlisted));
    assert_eq!(drain(&mut w), want);
}

/// An owner creature at the origin, another at x 11, and a sphere of radius 3 at the origin owned by the owner (or by
/// none), its first scan's events run: (world, area, owner, near, area effect).
fn linked(owned: bool) -> (World, u32, u32, u32, u32) {
    let (mut w, area) = scan_world();
    let owner = creature_at(&mut w, area, 0.0);
    let near = creature_at(&mut w, area, 11.0);
    let aoe = sphere_at(&mut w, area, 0.0, 3.0);
    let a = w.aoe_mut(aoe).unwrap();
    a.heartbeat_pending = false;
    a.owner = if owned { owner } else { OBJECT_INVALID };
    scan_area_of_effect(&mut w, aoe, None, None);
    drain(&mut w);
    (w, area, owner, near, aoe)
}

/// When a creature's position changes, the creature shall immediately set each area effect attached to it to its new
/// place first, whose own scan queues ENTER to a creature now inside. [OnPositionChanged 0x00697AE0 at 0x00697AE3;
/// MoveLinkedObjects 0x006969F0 at 0x00696A4C; AttachToObject 0x007E64D0: 0x007E6533, 0x007E6585; RemoveAttachedObject
/// 0x006983D0]
#[test]
fn a_creature_carries_its_attached_area_effects_where_it_moves() {
    use Setup::Reattached;

    #[derive(Clone, Copy)]
    enum Setup {
        Owned,
        /// Owned by none.
        Unowned,
        /// The owner does not move.
        Still,
        /// Attached to the owner, then to another at x -5, which moves to x -8.
        Reattached,
        /// A second area effect owned too, the first's owner cleared.
        Second,
    }
    // (case, setup, the first area effect's place after, the near one listed)
    let v = Vec3::new;
    #[rustfmt::skip]
    let cases: [(&str, Setup, Vec3, bool); 5] = [
        ("owned: to the owner's place, entering the near one", Setup::Owned, v(10.0, 0.0, 0.0), true),
        ("owned by none: left", Setup::Unowned, Vec3::ZERO, false),
        ("an owner not moved: nothing", Setup::Still, Vec3::ZERO, false),
        ("the old owner's move leaves it, the new one's takes it", Reattached, v(-8.0, 0.0, 0.0), false),
        ("only the one taken off stays", Setup::Second, Vec3::ZERO, false),
    ];
    for (case, setup, at, near_listed) in cases {
        let (mut w, area, owner, near, aoe) = linked(!matches!(setup, Setup::Unowned));
        let waiting = w.queue_len();
        let mut second = None;
        match setup {
            Setup::Reattached => {
                let other = creature_at(&mut w, area, -5.0);
                attach_to_object(&mut w, aoe, other);
                assert!(owned_areas_of_effect(&mut w, owner).is_empty(), "{case}");
                assert_eq!(owned_areas_of_effect(&mut w, other), [aoe], "{case}");
                w.place_mut(other).unwrap().position = v(-8.0, 0.0, 0.0);
                move_linked_objects(&mut w, other);
            }
            Setup::Second => {
                let s = sphere_at(&mut w, area, 0.0, 3.0);
                attach_to_object(&mut w, s, owner);
                w.aoe_mut(aoe).unwrap().owner = OBJECT_INVALID;
                second = Some(s);
            }
            _ => {}
        }
        if !matches!(setup, Setup::Still) {
            w.place_mut(owner).unwrap().position = v(10.0, 0.0, 0.0);
        }
        move_linked_objects(&mut w, owner);
        assert_eq!(w.place(aoe).unwrap().position, at, "{case}");
        assert_eq!(listed(&w, near, aoe), near_listed, "{case}");
        if let Some(s) = second {
            assert_eq!(
                w.place(s).unwrap().position,
                v(10.0, 0.0, 0.0),
                "{case}: the other follows"
            );
        }
        match setup {
            Setup::Owned => assert_eq!(
                drain(&mut w),
                printed(ENTER, OBJECT_INVALID, near, 0, aoe, WhileListed),
                "{case}"
            ),
            Setup::Still => assert_eq!(w.queue_len(), waiting, "{case}: no scan, no event"),
            _ => {}
        }
    }
    // A placeable's area effect is on no list it carries: it stays behind; the placeable's place is set alone.
    let (mut w, area) = scan_world();
    let plate = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let near = creature_at(&mut w, area, 11.0);
    let aoe = sphere_at(&mut w, area, 0.0, 3.0);
    record_mut(&mut w, aoe).owner = plate;
    scan_area_of_effect(&mut w, aoe, None, None);
    drain(&mut w);
    let by_x = |w: &World| {
        w.objects_by_x(area)
            .into_iter()
            .filter(|&id| id == plate || id == near)
            .collect::<Vec<_>>()
    };
    assert_eq!(by_x(&w), [plate, near]);
    crate::world::placement::set_position(&mut w, &crate::game::NoTables, plate, xyz(20.0, 0.0, 0.0), false);
    assert_eq!(
        (w.place(plate).unwrap().position, w.place(aoe).unwrap().position),
        (xyz(20.0, 0.0, 0.0), Vec3::ZERO)
    );
    assert!(!listed(&w, near, aoe) && drain(&mut w).is_empty());
    assert_eq!(by_x(&w), [near, plate], "the area's list by x made again");
    // An inactive owner walking carries it all the same (every position change, active or not).
    let (mut w, _, owner, _, aoe) = linked(true);
    w.activity_mut(owner).unwrap().active = false;
    w.place_mut(owner).unwrap().position = xyz(10.0, 0.0, 0.0);
    crate::game::combat::aoe::creatures_moved(&mut w);
    assert_eq!(
        w.place(aoe).unwrap().position,
        xyz(10.0, 0.0, 0.0),
        "an inactive owner's walk"
    );
}

#[test]
fn an_aura_leaving_with_its_owner_cannot_exit_before_a_newcomers_enter() {
    let (mut w, _, owner, ally, aoe) = linked(true);
    w.place_mut(ally).unwrap().position = Vec3::X;
    scan_area_of_effect(&mut w, aoe, None, None);
    assert!(listed(&w, ally, aoe));
    let ran = with_scripts(&mut w, |f| leave_areas_of_effect(&mut f.game, owner));
    assert!(ran.is_empty());
    assert!(!listed(&w, ally, aoe));
    assert_eq!(
        crossings(&mut w),
        [(aoe, ENTER, ally), (aoe, EXIT, owner), (aoe, EXIT, ally)]
    );
}

#[test]
fn reattachment_refreshes_an_existing_member_without_reentering_a_new_one() {
    let (mut w, area, owner, newcomer, aoe) = linked(true);
    let staying = creature_at(&mut w, area, 1.0);
    w.place_mut(newcomer).unwrap().position = xyz(4.0, 0.0, 0.0);
    scan_area_of_effect(&mut w, aoe, None, None);
    drain(&mut w);
    assert!(listed(&w, staying, aoe) && !listed(&w, newcomer, aoe));

    let ran = with_scripts(&mut w, |f| {
        crate::world::placement::set_position(f.game.world, f.game.tables, owner, xyz(2.0, 0.0, 0.0), false);
        crate::game::combat::aoe::carry_attached(&mut f.game, owner);
    });
    assert_eq!(ran, printed(EXIT, OBJECT_INVALID, staying, 0, aoe, WhileUnlisted));
    assert_eq!(crossings(&mut w), [(aoe, ENTER, newcomer), (aoe, ENTER, staying)]);
    assert!(listed(&w, staying, aoe) && listed(&w, newcomer, aoe));
}

/// When the owner of an attached area effect is placed, the area effect shall do in this order: run EXIT for each other
/// listed creature inside, stand at the owner, queue ENTER to each inside. [ReattachAreasOfEffect 0x006B3070;
/// ReattachToOwner 0x007E5D80: 0x007E5E0D, 0x007E5E16, 0x007E5E24, 0x007E5E3B, 0x007E5E46]
#[test]
fn an_owners_placement_takes_its_area_effects_along_and_tells_those_inside_again() {
    // (case, others at x listed first, the owner listed first, the owner moved to x 10, EXIT run at once to, ENTER
    // queued to (the owner as 0))
    #[rustfmt::skip]
    let cases: [(&str, &[f32], bool, bool, &[usize], &[usize]); 4] = [
        ("one inside: EXIT at once, then ENTER", &[1.0], true, false, &[1], &[1]),
        ("one listed outside: no EXIT at once", &[5.0], true, false, &[], &[]),
        ("the owner, listed or not, is told nothing", &[], false, false, &[], &[]),
        ("moved: its move's scan enters the owner and the one beside", &[], true, true, &[], &[0, 1]),
    ];
    for (case, others, owner_listed, moved, exits, enters) in cases {
        let (mut w, area) = scan_world();
        let owner = creature_at(&mut w, area, 0.0);
        let aoe = sphere_at(&mut w, area, 0.0, 3.0);
        let a = record_mut(&mut w, aoe);
        a.owner = owner;
        a.heartbeat_pending = false;
        let mut who = vec![owner];
        for &x in others {
            let c = creature_at(&mut w, area, x);
            list_on(&mut w, c, aoe);
            who.push(c);
        }
        if moved {
            who.push(creature_at(&mut w, area, 11.0));
            w.place_mut(owner).unwrap().position = xyz(10.0, 0.0, 0.0);
        }
        if owner_listed {
            list_on(&mut w, owner, aoe);
        }
        let ran = with_scripts(&mut w, |f| crate::game::combat::aoe::carry_attached(&mut f.game, owner));
        let want: Vec<String> = exits
            .iter()
            .flat_map(|&i| printed(EXIT, OBJECT_INVALID, who[i], 0, aoe, WhileUnlisted))
            .collect();
        assert_eq!(ran, want, "{case}");
        let entered: Vec<u32> = crossings(&mut w)
            .into_iter()
            .filter(|e| e.1 == ENTER)
            .map(|e| e.2)
            .collect();
        assert_eq!(entered, enters.iter().map(|&i| who[i]).collect::<Vec<_>>(), "{case}");
        assert_eq!(regions(&w, owner), [aoe], "{case}: the owner listed once");
        assert_eq!(
            w.place(aoe).unwrap().position,
            w.place(owner).unwrap().position,
            "{case}"
        );
    }
    // A walk, then a placement there, then another area: it follows each time (the follow of a jump and of an area
    // change).
    let (mut w, _, owner, near, aoe) = linked(true);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.place_mut(owner).unwrap().position = xyz(10.0, 0.0, 0.0);
    assert_eq!(
        frame(&mut w, 16),
        printed(ENTER, OBJECT_INVALID, near, 0, aoe, WhileListed),
        "walked: follows"
    );
    let ran = with_scripts(&mut w, |f| crate::game::combat::aoe::carry_attached(&mut f.game, owner));
    assert_eq!(
        ran,
        printed(EXIT, OBJECT_INVALID, near, 0, aoe, WhileUnlisted),
        "placed there: EXIT at once"
    );
    assert_eq!(
        drain(&mut w),
        printed(ENTER, OBJECT_INVALID, near, 0, aoe, WhileListed),
        "then ENTER again"
    );
    assert!(listed(&w, owner, aoe) && listed(&w, near, aoe));
    w.put_in_area(owner, elsewhere);
    with_scripts(&mut w, |f| crate::game::combat::aoe::carry_attached(&mut f.game, owner));
    assert_eq!(w.place(aoe).unwrap().area, elsewhere, "another area: it goes too");
    // Taken out of its area with its owner, a rectangle joins the same area again with its owner, its corners laid at
    // the new place; one not put back enters no one.
    let (mut w, area, owner, near, aoe) = linked(true);
    {
        let a = record_mut(&mut w, aoe);
        (a.shape, a.width, a.length) = (b'R', 2.0, 4.0);
        a.place_corners(Vec3::ZERO, 0.0);
    }
    with_scripts(&mut w, |f| leave_areas_of_effect(&mut f.game, owner));
    w.place_mut(near).unwrap().position = xyz(1.0, 0.0, 0.0);
    crate::game::combat::aoe::creatures_moved(&mut w);
    assert!(!listed(&w, near, aoe), "in no area: enters no one");
    let at = xyz(5.0, 0.0, 0.0);
    w.place_mut(owner).unwrap().position = at;
    with_scripts(&mut w, |f| crate::game::combat::aoe::carry_attached(&mut f.game, owner));
    let (o, here) = (w.aoe(aoe).unwrap(), w.place(aoe).unwrap());
    let mut laid = o.clone();
    laid.place_corners(at, here.facing());
    assert_eq!(
        (here.area, &record(&w, aoe).corners),
        (area, &laid.corners),
        "joined again, corners laid there"
    );
    // Placed while inactive or dead, the owner carries nothing; alive and active again, it does.
    let (mut w, _, owner, _, aoe) = linked(true);
    w.place_mut(owner).unwrap().position = xyz(10.0, 0.0, 0.0);
    for (case, active, dead, at) in [
        ("inactive: left where it was", false, false, Vec3::ZERO),
        ("dead: left where it was", true, true, Vec3::ZERO),
        ("active and alive: carried", true, false, xyz(10.0, 0.0, 0.0)),
    ] {
        w.activity_mut(owner).unwrap().active = active;
        w.set_dead_for_test(owner, dead);
        with_scripts(&mut w, |f| crate::game::combat::aoe::carry_attached(&mut f.game, owner));
        assert_eq!(w.place(aoe).unwrap().position, at, "{case}");
    }
}

/// When an owner whose attached rectangle does not hold it at its new place is placed, the owner shall be entered in
/// the rectangle again by its region diff, ENTER queued for it, and stay listed in it.
/// [CCCreature::ReattachAreasOfEffect 0x006B3070: the gather first, `FindOrAppend` of each attached id after
/// `ReattachToOwner` 0x007E5D80, then `UpdateTriggerSet` 0x006AE100]
#[test]
fn an_owner_its_carried_rectangle_does_not_hold_is_entered_again() {
    let (mut w, _, owner, _, aoe) = linked(true);
    {
        let a = record_mut(&mut w, aoe);
        (a.shape, a.width, a.length) = (b'R', 2.0, 4.0);
        a.place_corners(Vec3::ZERO, 0.0);
    }
    scan_area_of_effect(&mut w, aoe, None, None);
    drain(&mut w);
    assert!(listed(&w, owner, aoe), "fixture: listed where it stands");
    w.place_mut(owner).unwrap().position = xyz(10.0, 0.0, 0.0);
    with_scripts(&mut w, |f| crate::game::combat::aoe::carry_attached(&mut f.game, owner));
    let entered: Vec<u32> = crossings(&mut w)
        .into_iter()
        .filter(|e| e.1 == ENTER)
        .map(|e| e.2)
        .collect();
    assert!(entered.contains(&owner), "{entered:?}");
    assert!(listed(&w, owner, aoe), "listed again");
}

/// When a script puts a creature in another area, the creature shall immediately take its area effects out of the old
/// area, running EXIT on each one's script for each creature listed in it and inside. [CCObject::SetLocation
/// 0x00696FB4; CCCreature::RemoveFromArea 0x006B6E60, CALL EAX at 0x006B6F32; CCAreaOfEffectObject::RemoveFromArea
/// 0x007E5670]
#[test]
fn a_creature_put_in_another_area_takes_its_area_effects_out_of_the_old() {
    let (mut w, area, owner, _, aoe) = linked(true);
    let inside = creature_at(&mut w, area, 1.0);
    enter_regions(&mut w, inside, vec![aoe]);
    drain(&mut w);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let waiting = creature_at(&mut w, elsewhere, 1.0);
    let ran = with_scripts(&mut w, |f| {
        crate::game::commands::script_commands::set_location(&mut f.game, owner, elsewhere, Vec3::ZERO, None);
    });
    assert!(!listed(&w, inside, aoe));
    let exits: Vec<Vec<String>> = ran.chunks(6).map(<[String]>::to_vec).collect();
    assert!(
        exits.contains(&printed(EXIT, OBJECT_INVALID, inside, 0, aoe, WhileUnlisted)),
        "{ran:?}"
    );
    assert!(!exits.contains(&printed(EXIT, OBJECT_INVALID, waiting, 0, aoe, WhileUnlisted)));
    let arrivals: Vec<_> = crossings(&mut w)
        .into_iter()
        .filter(|e| e.2 == waiting)
        .map(|e| e.1)
        .collect();
    assert_eq!(arrivals, [ENTER], "the new area receives a single crossing");
}

/// When a script puts a creature in another area, the creature shall immediately end its barks, clear its movement path
/// and reset its root motion. [CCCreature::RemoveFromArea 0x006B6E60: CALL 0x006B6E81, CALL 0x006B6E93,
/// ResetRootMotion 0x006A2150 at 0x006B6F52]
#[test]
fn a_creature_put_in_another_area_ends_its_barks_and_path() {
    use crate::conversation::ambient::BarkClear;
    use crate::world::state::movement_controller::PathCleared;
    let (mut w, area) = crate::test_support::world();
    let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    crate::test_support::set_health(&mut w, c, 10.0);
    w.creature_mut(c).unwrap().root_motion = crate::ai::movement::root_motion::holding_a_clip();
    let elsewhere = w.add(ObjectType::Area, "b", "b", OBJECT_INVALID, Vec3::ZERO);
    crate::game::commands::script_commands::set_location(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        elsewhere,
        Vec3::ZERO,
        None,
    );
    assert!(w.bark_clears().0.contains(&BarkClear::of(c, true)));
    assert_eq!(w.told::<PathCleared>(), [PathCleared { creature: c }]);
    assert!(!w.creature_data(c).root_motion.is_root_motion_clip_held());
    assert!(w.ecs().resource::<SyncRequests>().0.is_empty());
}

/// Whenever a creature's regions are sought, the creature shall answer them in the order they entered its area, one
/// that left the area and came back last, and its regions' diff shall tell them ENTER in that order.
/// [GetAreasOfEffectAffecting 0x0073EFE0, the walk of the area's +0x1C0 at 0x0073F000; the pushes 0x007E63C6 and
/// 0x0079B716; UpdateTriggerSet 0x006AE100]
#[test]
fn a_creatures_regions_come_in_the_order_they_entered_its_area() {
    let (mut w, area) = scan_world();
    let aoe = sphere_at(&mut w, area, 0.0, 1.0);
    let trigger = square_trigger(&mut w, area);
    let c = creature_at(&mut w, area, 0.0);
    assert_eq!(regions_at(&w, c), [aoe, trigger], "as they entered");
    let elsewhere = w.add(ObjectType::Area, "b", "b", OBJECT_INVALID, Vec3::ZERO);
    w.put_in_area(aoe, elsewhere);
    w.put_in_area(aoe, area);
    assert!(aoe < trigger, "the area effect is the older object");
    assert_eq!(
        regions_at(&w, c),
        [trigger, aoe],
        "the one that came back is the latest"
    );
    told(&mut w);
    let set = regions_at(&w, c);
    enter_regions(&mut w, c, set);
    assert_eq!(told(&mut w), [(trigger, ENTER), (aoe, ENTER)]);
}

/// When a script asks GetCreaturesInAOE, the area effect shall immediately answer its listed creatures in the order
/// they joined its area, one that left the area and came back last. [GetCreaturesInAOE 0x00672CC0 at 0x00672DF9;
/// GetCreaturesInside 0x007E5E60, the walk at 0x007E5E90; AddToObjectLists 0x00682450 by 0x00682420]
#[test]
fn the_creatures_in_an_area_effect_come_in_the_order_they_joined_its_area() {
    let (mut w, area) = scan_world();
    let aoe = sphere_at(&mut w, area, 0.0, 3.0);
    let first = creature_at(&mut w, area, 0.0);
    let second = creature_at(&mut w, area, 0.0);
    let elsewhere = w.add(ObjectType::Area, "b", "b", OBJECT_INVALID, Vec3::ZERO);
    w.put_in_area(first, elsewhere);
    w.put_in_area(first, area);
    for c in [first, second] {
        enter_regions(&mut w, c, vec![aoe]);
    }
    let inside = call(&mut w, first, GET_CREATURES_IN_AOE, &[O(aoe)]);
    assert_eq!(inside, [Value::array(OBJECTS, vec![O(second), O(first)])]);
}

/// AttachToObject (0x007E64D0) appends through AddAttachedObject (0x00698C70). MoveLinkedObjects
/// (0x006969F0) moves them in that order, which determines the order of ScanCreatures (0x007E5950).
#[test]
fn proof_ability_attached_aura_event_order() {
    let (mut w, area) = scan_world();
    let c = creature_at(&mut w, area, 0.0);
    let other = creature_at(&mut w, area, 10.0);
    let older = sphere_at(&mut w, area, 0.0, 1.0);
    let newer = sphere_at(&mut w, area, 0.0, 1.0);
    attach_to_object(&mut w, newer, c);
    attach_to_object(&mut w, older, c);
    w.place_mut(c).unwrap().position = Vec3::X * 10.0;
    move_linked_objects(&mut w, c);
    let entered: Vec<_> = crossings(&mut w)
        .into_iter()
        .filter(|&(_, kind, who)| kind == ENTER && who == other)
        .map(|(id, _, _)| id)
        .collect();
    assert_eq!(entered, [newer, older]);
    // Drawn walks batch their region updates. They must use the same attachment order.
    w.place_mut(c).unwrap().position = Vec3::ZERO;
    crate::game::combat::aoe::creatures_moved_subset(&mut w, &[c]);
    let exited: Vec<_> = crossings(&mut w)
        .into_iter()
        .filter(|&(_, kind, who)| kind == EXIT && who == other)
        .map(|(id, _, _)| id)
        .collect();
    assert_eq!(exited, [newer, older]);
}

/// When the controlled creature crosses a music region, the region shall immediately ask the music for its enter state
/// as the creature comes in and for its exit state as it goes out; a region destroyed while the creature stands in it is
/// left in silence. [CCCreature::UpdateTriggerSet 0x006AE100; CCTrigger::RaiseEnterOrExitEvent 0x00799850;
/// CCTriggerAudioMusicVolume::OnEnter 0x00799380, OnExit 0x00799A80; CCTrigger::RemoveFromArea 0x0079ACF0]
#[test]
fn the_controlled_creature_crossing_a_music_region_asks_its_states_and_a_destroyed_one_asks_none() {
    use crate::audio::music_volume_trigger::{MusicStateOrder, MusicVolumeTrigger};
    use crate::gui::sound::SoundRequest;
    use crate::world::objects::trigger::{Trigger, TriggerClass};
    let asked = |w: &mut World| {
        let orders: Vec<i32> = w
            .told::<SoundRequest>()
            .iter()
            .filter_map(|r| match r {
                SoundRequest::MusicIntensity(MusicStateOrder { state, .. }) => Some(*state),
                _ => None,
            })
            .collect();
        w.forget_told::<SoundRequest>();
        orders
    };
    for destroyed in [false, true] {
        let (mut w, area) = scan_world();
        let c = creature_at(&mut w, area, 5.0);
        crate::game::party::selection::set_selection(&mut w, c, false);
        let music = square_trigger(&mut w, area);
        let mut trigger = Trigger::made(crate::world::area::MUSIC_REGION);
        trigger.class = TriggerClass::MusicVolume(MusicVolumeTrigger::from_file(7, 3, 0, 0));
        w.insert_part(music, trigger);
        asked(&mut w);
        let walk = |w: &mut World, x: f32| {
            w.place_mut(c).unwrap().position = Vec3::new(x, 0.0, 0.0);
            refresh_trigger_membership(w, c);
        };
        walk(&mut w, 0.0);
        assert_eq!(asked(&mut w), [7], "in");
        if destroyed {
            w.destroy(music);
        }
        walk(&mut w, 5.0);
        let out: &[i32] = if destroyed { &[] } else { &[3] };
        assert_eq!(asked(&mut w), out, "out, destroyed: {destroyed}");
    }
}
