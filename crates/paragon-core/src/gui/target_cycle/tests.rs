use super::selection::TARGETED;
use super::*;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::{Object, ObjectType};

/// Fixture: an id no object has.
const GONE: u32 = 0x7FFF_0000;

/// The console line's name: the object's tag.
fn tag(o: &Object) -> String {
    o.tag.clone()
}

fn creature(id: u32, x: i32) -> Candidate {
    Candidate {
        id,
        screen_x: x,
        is_creature: true,
        has_primary_action: true,
        flag_23c: true,
        selectable: true,
        distance_to_camera: 10.0,
        on_screen: true,
    }
}

/// A usable candidate (not a creature, with a primary action) at screen x `x`.
fn usable_at(id: u32, x: i32) -> Candidate {
    Candidate {
        is_creature: false,
        ..creature(id, x)
    }
}

/// A candidate passing every check of `rule`.
fn passing(rule: TargetRule, id: u32, x: i32) -> Candidate {
    match rule {
        TargetRule::Usable => usable_at(id, x),
        TargetRule::Creature | TargetRule::Hostile => creature(id, x),
    }
}

/// `TargetIterator::StepSortedTarget` 0x007C52C0 uses MSVC `_Sort` 0x007C51D0 with
/// `LessByScreenX` 0x007C4F50. Ties retain collection order up to 32 candidates.
#[test]
fn screen_x_ties_follow_the_games_sort() {
    let few: Vec<_> = (0..32).map(|id| creature(id, (id % 3) as i32)).collect();
    let mut current = None;
    for id in [
        0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30, 1, 4, 7, 10, 13, 16, 19, 22, 25, 28, 31, 2, 5, 8, 11, 14, 17, 20, 23,
        26, 29,
    ] {
        current = step_sorted_target(&few, TargetRule::Creature, current, 1);
        assert_eq!(current, Some(id));
    }

    // With 100 candidates, one to the right and 99 tied, _Median 0x007C4F80 orders
    // the first sample (0, 12, 24) as (12, 24, 0). _Unguarded_partition 0x007C5030
    // swaps the outlier at 24 with the last tie. A stable sort would start at 1.
    let mut many: Vec<_> = (0..100).map(|id| creature(id, 0)).collect();
    many[0].screen_x = 1;
    for (from, to) in [(None, 12), (Some(11), 24), (Some(23), 99), (Some(98), 0)] {
        assert_eq!(step_sorted_target(&many, TargetRule::Creature, from, 1), Some(to));
    }
}

/// 0x007C5430: only the controlled creature's area's objects are collected; none with nobody controlled or in no
/// area.
#[test]
fn only_the_controlled_creatures_area_is_collected() {
    let mut w = World::default();
    let (a, b) = (
        w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO),
        w.add(ObjectType::Area, "b", "b", 0, Vec3::ZERO),
    );
    let hero = w.hero();
    let here = w.add(ObjectType::Creature, "h", "h", a, Vec3::ZERO);
    let there = w.add(ObjectType::Creature, "t", "t", b, Vec3::ZERO);
    assert!(
        AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty(),
        "the hero is in no area"
    );
    w.put_in_area(hero, a);
    let ids = AreaObjectsIterator::new(&w).collect_candidates(&w);
    assert!(ids.contains(&here) && ids.contains(&hero) && !ids.contains(&there));
}

/// When the area's objects are collected for the target cycle, they shall come in the area's own list order, by
/// ascending world x and not by id, so that two candidates at one screen x are stepped in that order.
/// [AreaObjectsIterator::CollectCandidates 0x007C5430 walks area +0x690; CCArea::AddToObjectLists 0x00682450]
#[test]
fn the_areas_objects_are_collected_in_its_list_order_by_world_x() {
    let mut w = World::default();
    let a = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, a);
    // Made first, so the lower id, and standing at the greater x; each enters the area's lists.
    let east = w.add(ObjectType::Creature, "e", "e", 0, Vec3::new(9.0, 0.0, 0.0));
    let west = w.add(ObjectType::Creature, "w", "w", 0, Vec3::new(-9.0, 0.0, 0.0));
    w.put_in_area(east, a);
    w.put_in_area(west, a);
    let ids = AreaObjectsIterator::new(&w).collect_candidates(&w);
    let place = |id: u32| ids.iter().position(|&i| i == id).unwrap();
    assert!(place(west) < place(east));
}

/// `AreaObjectsIterator::CollectCandidates` 0x007C5430 iterates only area->objectIds.
/// The object's own area field cannot put it on that list.
#[test]
fn only_objects_in_the_area_list_are_collected() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    let east = w.add(ObjectType::Creature, "e", "e", 0, Vec3::new(9.0, 0.0, 0.0));
    let west = w.add(ObjectType::Creature, "w", "w", 0, Vec3::new(-9.0, 0.0, 0.0));
    // Set the area on the objects without updating its lists.
    w.place_mut(east).unwrap().area = area;
    w.place_mut(west).unwrap().area = area;
    let listed = w.add(ObjectType::Creature, "l", "l", area, Vec3::new(3.0, 0.0, 0.0));

    assert_eq!(AreaObjectsIterator::new(&w).collect_candidates(&w), [hero, listed]);
}

/// 0x007C5440: with nobody controlled nothing is collected, even with objects in areas.
#[test]
fn nothing_is_collected_with_nobody_controlled() {
    let mut w = World::default();
    let a = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, a);
    w.add(ObjectType::Creature, "h", "h", a, Vec3::ZERO);
    assert!(!AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty());
    // Nobody controlled, as before anyone is selected.
    w.party_state_mut().selection.put(&[]);
    assert!(AreaObjectsIterator::new(&w).collect_candidates(&w).is_empty());
}

/// `AreaObjectsIterator::IsCandidate` (0x007C4C90): an object is offered exactly when the iterator's own rule (its
/// +0x8 slot, called at 0x007C4C98) accepts it, its answer unchanged. A creature without an action, an object with
/// an action, and a creature with one: each rule offers its own set and no other.
#[test]
fn is_candidate_0x007c4c90_offers_exactly_what_the_iterators_rule_accepts() {
    let bare_creature = Candidate {
        has_primary_action: false,
        ..creature(1, 100)
    };
    let usable = usable_at(2, 200);
    let acting_creature = creature(3, 300);
    let cs = [bare_creature, usable, acting_creature];
    let offered = |rule: TargetRule| {
        let mut seen: Vec<u32> = Vec::new();
        let mut at = None;
        for _ in 0..cs.len() {
            at = step_sorted_target(&cs, rule, at, 1);
            if let Some(id) = at.filter(|id| !seen.contains(id)) {
                seen.push(id);
            }
        }
        seen
    };
    assert_eq!(offered(TargetRule::Creature), vec![1, 3]);
    assert_eq!(offered(TargetRule::Hostile), vec![2, 3]);
    assert_eq!(offered(TargetRule::Usable), vec![2]);
}

/// The rule's shared tail is part of its answer: an object failing it is not offered by any rule.
#[test]
fn is_candidate_0x007c4c90_rejects_what_fails_the_rules_shared_tail() {
    let far = Candidate {
        distance_to_camera: 41.0,
        ..creature(1, 100)
    };
    let hidden = Candidate {
        flag_23c: false,
        ..creature(2, 200)
    };
    let inactive = Candidate {
        selectable: false,
        ..creature(3, 300)
    };
    let off_screen = Candidate {
        on_screen: false,
        ..creature(4, 400)
    };
    let edge = Candidate {
        distance_to_camera: 40.0,
        ..creature(5, 500)
    };
    let cs = [far, hidden, inactive, off_screen, edge];
    for rule in [TargetRule::Creature, TargetRule::Hostile] {
        assert_eq!(step_sorted_target(&cs, rule, None, 1), Some(5));
        assert_eq!(step_sorted_target(&cs, rule, Some(5), -1), Some(5));
    }
    assert_eq!(step_sorted_target(&cs, TargetRule::Usable, None, 1), None);
}

/// `StepSortedTarget` 0x007C52C0 clamps at the ends. A missing selection starts at
/// index -1, so either direction lands on the leftmost candidate. Screen x is signed
/// (`LessByScreenX` 0x007C4F50) and a tie between two neighbours retains collection order.
#[test]
fn stepping_in_signed_screen_order_clamps_in_both_directions() {
    for rule in [TargetRule::Creature, TargetRule::Hostile, TargetRule::Usable] {
        let cs = [passing(rule, 1, 300), passing(rule, 2, 100), passing(rule, 3, 200)];
        for (from, next, previous) in [
            (None, 2, 2),
            (Some(1), 1, 3),
            (Some(2), 3, 2),
            (Some(3), 1, 2),
            (Some(GONE), 2, 2),
        ] {
            assert_eq!(step_sorted_target(&cs, rule, from, 1), Some(next), "{rule:?} {from:?}");
            assert_eq!(
                step_sorted_target(&cs, rule, from, -1),
                Some(previous),
                "{rule:?} {from:?}"
            );
        }
        assert_eq!(step_sorted_target(&[], rule, None, 1), None);
        let mut offscreen = passing(rule, 4, 150);
        offscreen.on_screen = false;
        let mixed = [cs[0], cs[1], cs[2], offscreen];
        assert_eq!(step_sorted_target(&mixed, rule, Some(2), 1), Some(3));
        assert_eq!(step_sorted_target(&mixed, rule, Some(3), -1), Some(2));
        assert_eq!(step_sorted_target(&[offscreen], rule, Some(4), 1), None);
    }
    for (xs, order) in [([0, -50, 5, 8], [2, 1, 3, 4]), ([100, 0, 100, 200], [2, 1, 3, 4])] {
        let cs = [
            creature(1, xs[0]),
            creature(2, xs[1]),
            creature(3, xs[2]),
            creature(4, xs[3]),
        ];
        let mut current = None;
        for id in order {
            current = step_sorted_target(&cs, TargetRule::Creature, current, 1);
            assert_eq!(current, Some(id), "{xs:?}");
        }
        assert_eq!(step_sorted_target(&cs, TargetRule::Creature, Some(4), -1), Some(3));
    }
}

/// A world with the hero controlled and alive, and a living creature `pending` beside it.
fn targeting_world() -> (World, u32, u32) {
    let mut w = World::default();
    let hero = w.hero();
    w.party_state_mut().selection.put(&[hero]);
    w.set_dead_for_test(hero, false);
    let pending = w.add(ObjectType::Creature, "p", "p", 0, Vec3::ZERO);
    w.set_dead_for_test(pending, false);
    (w, hero, pending)
}

/// `GetTargetingStartObjectId` 0x0070C7D0 asks CanGlow only for a resolved pending
/// target. It accepts a live glowing object before even considering the selected id.
#[test]
fn a_live_glowing_pending_target_takes_priority_over_the_selection() {
    let (mut w, _, pending) = targeting_world();
    for (id, dead, glows, expected) in [
        (Some(pending), false, true, Some(pending)),
        (Some(pending), true, true, Some(77)),
        (Some(pending), true, false, Some(77)),
        (Some(pending), false, false, Some(77)),
        (Some(GONE), false, true, Some(77)),
        (None, false, true, Some(77)),
    ] {
        w.set_dead_for_test(pending, dead);
        let mut asked = None;
        let start = get_targeting_start_object_id(&w, id, Some(77), |id, o| {
            asked = Some((id, o.tag.clone()));
            glows
        });
        assert_eq!(start, expected, "{id:?} dead {dead} glows {glows}");
        assert_eq!(asked, (id == Some(pending)).then(|| (pending, "p".to_string())));
    }
}

/// 0x0070C80D..0x0070C82E returns a selected id without checking it, then tries the
/// controlled creature regardless of death or glow. Neither means no target.
#[test]
fn targeting_falls_back_to_selection_then_controlled_creature() {
    let (mut w, hero, pending) = targeting_world();
    assert_eq!(get_targeting_start_object_id(&w, None, None, |_, _| false), Some(hero));
    w.set_dead_for_test(hero, true);
    w.set_dead_for_test(pending, true);
    for (selected, expected) in [
        (Some(GONE), Some(GONE)),
        (Some(pending), Some(pending)),
        (None, Some(hero)),
    ] {
        assert_eq!(
            get_targeting_start_object_id(&w, None, selected, |_, _| false),
            expected
        );
    }
    w.party_state_mut().selection.put(&[]);
    for id in [None, Some(pending)] {
        assert_eq!(get_targeting_start_object_id(&w, id, None, |_, _| true), None);
    }
}

/// 0x0070D09B (`CMP ESI, [0x00C06794] / JZ 0x0070D159`): the id already selected changes nothing and calls nothing,
/// for an object and for none (-1) alike.
#[test]
fn select_target_0x0070d030_of_the_same_id_does_nothing() {
    let (w, _, pending) = targeting_world();
    let mut selected = Some(pending);
    let mut named = false;
    let answer = select_target(&w, &mut selected, Some(pending), |_| {
        named = true;
        String::new()
    });
    assert_eq!(answer, None);
    assert!(!named, "no console line is made");
    assert_eq!(selected, Some(pending));
    let mut none = None;
    assert_eq!(select_target(&w, &mut none, None, |_| String::new()), None);
}

/// `SelectTarget` 0x0070D030 stores every new id. A resolved object also gets a
/// console line, and even a change to a missing id or none updates look-at and hover.
#[test]
fn select_target_0x0070d030_stores_the_new_id_and_sends_the_line_only_for_an_object_that_is_there() {
    let (w, _, pending) = targeting_world();
    for (case, from, to, line) in [
        (
            "an object that is there",
            None,
            Some(pending),
            Some("<p> targeted".to_string()),
        ),
        ("an id whose object is gone", Some(pending), Some(GONE), None),
        ("none", Some(pending), None, None),
    ] {
        let mut selected = from;
        let answer = select_target(&w, &mut selected, to, |o| format!("<{}>", o.tag));
        assert_eq!(answer, Some(line), "{case}");
        assert_eq!(selected, to, "{case}");
    }
}

/// The engine routes both targeting messages (0x0070D650, 0x0070D680) through the
/// analog handler. `SelectTarget` 0x0070D030 sends a console line only on a change.
#[test]
fn activating_target_mode_selects_the_start_and_only_announces_a_change() {
    let (mut w, hero, pending) = targeting_world();
    let other = w.add(ObjectType::Creature, "o", "o", 0, Vec3::ZERO);
    for (id, before, glows, after) in [
        (Some(pending), Some(other), true, Some(pending)),
        (Some(pending), Some(other), false, Some(other)),
        (Some(pending), Some(hero), true, Some(pending)),
        (None, Some(pending), true, Some(pending)),
        (Some(GONE), Some(GONE), true, Some(GONE)),
        (None, None, true, Some(hero)),
    ] {
        let mut selected = before;
        let result = handle_message_activate_analog_target_mode_message(&w, id, &mut selected, |_, _| glows, tag);
        assert_eq!(selected, after);
        if before == after {
            assert_eq!(result, None);
        } else if after == Some(pending) {
            assert_eq!(result, Some(Some("p targeted".to_string())));
        } else {
            assert!(matches!(result, Some(Some(_))));
        }
    }
    w.set_dead_for_test(pending, true);
    let mut selected = Some(other);
    assert_eq!(
        handle_message_activate_analog_target_mode_message(&w, Some(pending), &mut selected, |_, _| true, tag),
        None
    );
    assert_eq!(selected, Some(other));
    w.party_state_mut().selection.put(&[]);
    let mut selected = None;
    assert_eq!(
        handle_message_activate_analog_target_mode_message(&w, None, &mut selected, |_, _| true, tag),
        None
    );
    assert_eq!(selected, None);
}

/// One row of the candidate rules' table: the rule, its exe address, the case, how the case differs from a
/// candidate passing every check of the rule, and whether the rule accepts it.
type RuleRow = (TargetRule, &'static str, &'static str, fn(&mut Candidate), bool);

fn row(rule: TargetRule, addr: &'static str, case: &'static str, edit: fn(&mut Candidate), accepted: bool) -> RuleRow {
    (rule, addr, case, edit, accepted)
}

/// The radius starts at 40 m (0x00AD1C60).
/// Each rule's five checks (the head, the flag at +0x23C, slot 0x6C `IsActive`, the radius, on screen): failing one
/// rejects, all passing accepts. The radius rejects only when it is less than the distance: exactly at it is
/// accepted. The creature rule's head is the type byte 6 (0x0070BFB5) and does not ask the primary action; the
/// hostile rule's is the primary action kind not 0 (0x0070EF40) and tests no type byte; the usable rule's is a
/// primary action and not a creature (0x0070EFC0, 0x0070EFC6).
#[test]
fn the_candidate_rules_accept_exactly_what_passes_their_checks() {
    use TargetRule::{Creature, Hostile, Usable};
    let rows = [
        row(
            Creature,
            "0x0070BFB5",
            "not a creature",
            |c| c.is_creature = false,
            false,
        ),
        row(Creature, "0x0070BFBB", "flag 23c clear", |c| c.flag_23c = false, false),
        row(Creature, "0x0070BFCD", "unselectable", |c| c.selectable = false, false),
        row(
            Creature,
            "0x0070BFE5",
            "at the radius",
            |c| c.distance_to_camera = 40.0,
            true,
        ),
        row(
            Creature,
            "0x0070BFE5",
            "past the radius",
            |c| c.distance_to_camera = 40.01,
            false,
        ),
        row(Creature, "0x0070BFF7", "off screen", |c| c.on_screen = false, false),
        row(Creature, "0x0070C003", "every check passes", |_| {}, true),
        row(
            Creature,
            "0x0070C003",
            "no primary action (not asked)",
            |c| c.has_primary_action = false,
            true,
        ),
        row(
            Hostile,
            "0x0070EF40",
            "no primary action, a creature",
            |c| c.has_primary_action = false,
            false,
        ),
        row(
            Hostile,
            "0x0070EF40",
            "no primary action, not a creature",
            |c| {
                c.has_primary_action = false;
                c.is_creature = false;
            },
            false,
        ),
        row(
            Hostile,
            "0x0070EF20",
            "the type is not asked",
            |c| c.is_creature = false,
            true,
        ),
        row(Hostile, "0x0070EF49", "flag 23c clear", |c| c.flag_23c = false, false),
        row(Hostile, "0x0070EF58", "unselectable", |c| c.selectable = false, false),
        row(
            Hostile,
            "0x0070EF75",
            "at the radius",
            |c| c.distance_to_camera = 40.0,
            true,
        ),
        row(
            Hostile,
            "0x0070EF75",
            "past the radius",
            |c| c.distance_to_camera = 40.01,
            false,
        ),
        row(Hostile, "0x0070EF88", "off screen", |c| c.on_screen = false, false),
        row(Hostile, "0x0070EF8B", "every check passes", |_| {}, true),
        row(
            Usable,
            "0x0070EFC0",
            "no primary action",
            |c| c.has_primary_action = false,
            false,
        ),
        row(Usable, "0x0070EFC6", "a creature", |c| c.is_creature = true, false),
        row(Usable, "0x0070EFCF", "flag 23c clear", |c| c.flag_23c = false, false),
        row(Usable, "0x0070EFDE", "unselectable", |c| c.selectable = false, false),
        row(
            Usable,
            "0x0070EFFB",
            "at the radius",
            |c| c.distance_to_camera = 40.0,
            true,
        ),
        row(
            Usable,
            "0x0070EFFB",
            "past the radius",
            |c| c.distance_to_camera = 40.01,
            false,
        ),
        row(Usable, "0x0070F00E", "off screen", |c| c.on_screen = false, false),
        row(Usable, "0x0070F011", "every check passes", |_| {}, true),
    ];
    for (rule, addr, case, edit, accepted) in rows {
        let mut c = passing(rule, 1, 0);
        edit(&mut c);
        assert_eq!(c.accepts(rule), accepted, "{rule:?} {addr}: {case}");
    }
}

/// 0x0070EF3E tests the kind against 0 alone, and no type byte follows: an item, whose kind `GetPrimaryActionKind`
/// (0x0070CAD0) gives as 7, is a hostile candidate.
#[test]
fn hostile_rule_takes_an_item_by_its_kind() {
    use crate::gui::explore_actions::{KIND_ITEM, get_primary_action_kind};
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    let kind = get_primary_action_kind(&w, &NoData, item);
    assert_eq!(kind, KIND_ITEM);
    let mut c = usable_at(item, 0);
    c.has_primary_action = kind != 0;
    assert!(c.accepts(TargetRule::Hostile));
}

/// 0x0070EF54 calls slot 0x6C of the +0x70 holder, `CCObject::IsActive` (0x00699FA0): an object not active, or
/// active with its deactivation pending, is no candidate, whatever its kind.
#[test]
fn hostile_rule_asks_is_active_of_the_object() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let id = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let candidate = |w: &World| Candidate {
        selectable: w.activity(id).unwrap().is_active(),
        ..creature(id, 0)
    };
    w.activity_mut(id).unwrap().active = true;
    w.activity_mut(id).unwrap().deactivating = false;
    assert!(candidate(&w).accepts(TargetRule::Hostile));
    w.activity_mut(id).unwrap().deactivating = true;
    assert!(!candidate(&w).accepts(TargetRule::Hostile));
    w.activity_mut(id).unwrap().deactivating = false;
    w.activity_mut(id).unwrap().active = false;
    assert!(!candidate(&w).accepts(TargetRule::Hostile));
}

struct NoData;
impl crate::gui::explore_actions::ActionHost for NoData {
    fn data(&self) -> &dyn crate::world::game::Data {
        &crate::game::NO_TABLES
    }
    fn has_conversation(&self, _: u32) -> bool {
        false
    }
}

/// The hostile rule's head is `GetPrimaryActionKind` (0x0070CAD0): a placeable offering no action (no state row, so
/// Action0 and Action1 are 0) has kind 0, so it is no candidate even though it is active.
#[test]
fn a_placeable_with_no_action_has_no_primary_kind() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let kind = crate::gui::explore_actions::get_primary_action_kind(&w, &NoData, chest);
    assert_eq!(kind, 0);
    let mut c = usable_at(chest, 0);
    c.has_primary_action = kind != 0;
    assert!(!c.accepts(TargetRule::Hostile));
}

/// AreaObjectsIterator 0x007C5430 enumerates only the area's objectIds.
#[test]
fn proof_camera_cycle_excludes_creatures_missing_from_the_area_list() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", 0, Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    let id = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    w.place_mut(id).unwrap().area = area;
    assert!(!w.objects_by_x(area).contains(&id));
    assert!(!AreaObjectsIterator::new(&w).collect_candidates(&w).contains(&id));
}

/// `x` as the handler of `step` sees it: the previous handlers' layouts are the next handlers' mirrored.
fn at_x(step: i32, x: i32) -> i32 {
    if step > 0 { x } else { 400 - x }
}

/// The six `SelectNext/Previous...Message` handlers.
#[derive(Clone, Copy, Debug)]
enum Cycle {
    NextCreature,
    PreviousCreature,
    NextHostile,
    PreviousHostile,
    NextUsable,
    PreviousUsable,
}

impl Cycle {
    const ALL: [Self; 6] = [
        Self::NextCreature,
        Self::PreviousCreature,
        Self::NextHostile,
        Self::PreviousHostile,
        Self::NextUsable,
        Self::PreviousUsable,
    ];

    fn rule(self) -> TargetRule {
        match self {
            Self::NextCreature | Self::PreviousCreature => TargetRule::Creature,
            Self::NextHostile | Self::PreviousHostile => TargetRule::Hostile,
            Self::NextUsable | Self::PreviousUsable => TargetRule::Usable,
        }
    }

    fn step(self) -> i32 {
        match self {
            Self::NextCreature | Self::NextHostile | Self::NextUsable => 1,
            Self::PreviousCreature | Self::PreviousHostile | Self::PreviousUsable => -1,
        }
    }

    /// The handler's address and, in it, the candidate rule's use, the step into `SelectTarget`, and the
    /// `MOV AL, 1` that always takes the message.
    fn at(self) -> &'static str {
        match self {
            Self::NextCreature => {
                "0x0070EE10: rule 0x0070EE3B, step 0x0070EE58 .. 0x0070EE60 (none: 0x007C5352 .. 0x007C5402), taken 0x0070EE76"
            }
            Self::PreviousCreature => {
                "0x0070EE90: rule 0x0070EEBB, step 0x0070EECA .. 0x0070EEE0 (none: 0x0070EEDD), taken 0x0070EEF6"
            }
            Self::NextHostile => {
                "0x0070F400: rule 0x0070F42B, step 0x0070F43A .. 0x0070F450 (none: 0x0070F44D), taken 0x0070F466"
            }
            Self::PreviousHostile => {
                "0x0070F480: rule 0x0070F4AB, step 0x0070F4BA .. 0x0070F4D0 (none: 0x0070F4CD), taken 0x0070F4E6"
            }
            Self::NextUsable => {
                "0x0070F500: rule 0x0070F52B, step 0x0070F53A .. 0x0070F550 (none: 0x0070F54D), taken 0x0070F566"
            }
            Self::PreviousUsable => {
                "0x0070F580: rule 0x0070F5AB, step 0x0070F5BA .. 0x0070F5D0 (none: 0x0070F5CD), taken 0x0070F5E6"
            }
        }
    }

    fn run(
        self,
        w: &World,
        candidates: &[Candidate],
        selected: &mut Option<u32>,
        name: impl FnOnce(&Object) -> String,
    ) -> Option<Option<String>> {
        match self {
            Self::NextCreature => handle_message_select_next_creature_target_message(w, candidates, selected, name),
            Self::PreviousCreature => {
                handle_message_select_previous_creature_target_message(w, candidates, selected, name)
            }
            Self::NextHostile => handle_message_select_next_hostile_target_message(w, candidates, selected, name),
            Self::PreviousHostile => {
                handle_message_select_previous_hostile_target_message(w, candidates, selected, name)
            }
            Self::NextUsable => handle_message_select_next_usable_object_message(w, candidates, selected, name),
            Self::PreviousUsable => handle_message_select_previous_usable_object_message(w, candidates, selected, name),
        }
    }
}

/// Calls the linear (0x0070D650) or the analog (0x0070D680) activate handler, the pending target glowing or not.
fn activate(
    analog: bool,
    w: &World,
    pending: Option<u32>,
    selected: &mut Option<u32>,
    glows: bool,
) -> Option<Option<String>> {
    let can_glow = move |_: u32, _: &Object| glows;
    if analog {
        handle_message_activate_analog_target_mode_message(w, pending, selected, can_glow, tag)
    } else {
        handle_message_activate_linear_target_mode_message(w, pending, selected, can_glow, tag)
    }
}

/// 0x0070D66E and 0x0070D690 (`MOV AL, 1`): the message is always taken: whatever the state, the start is selected,
/// the selected target afterwards being the start the state gives, and both handlers answer alike.
#[test]
fn the_activate_target_mode_messages_always_take_the_message() {
    let (w, hero, pending) = targeting_world();
    for glows in [true, false] {
        for (pending_id, before) in [
            (None, None),
            (Some(GONE), Some(GONE)),
            (Some(pending), None),
            (None, Some(hero)),
            (Some(pending), Some(hero)),
        ] {
            let start = get_targeting_start_object_id(&w, pending_id, before, |_, _| glows);
            let (mut analog, mut linear) = (before, before);
            let a = activate(true, &w, pending_id, &mut analog, glows);
            let l = activate(false, &w, pending_id, &mut linear, glows);
            assert_eq!(analog, start, "{pending_id:?} {before:?} {glows}");
            assert_eq!((a, analog), (l, linear), "{pending_id:?} {before:?} {glows}");
        }
    }
}

/// Each of the six handlers steps from the selected target to the next (or previous) on screen, clamped at the end
/// and not wrapped, and the message is always taken (`MOV AL, 1`). 0x007C5392 .. 0x007C53A6 into 0x0070D09B: at the
/// end the same id is selected, which changes nothing and sends no line. 0x007C535B .. 0x007C5383: no selected
/// target (-1), or one not among the candidates, is index -1, so the leftmost is selected. Whatever the selection
/// the handler ends on `step_sorted_target`'s answer, a creature offered by none of the usable rule's candidates
/// included.
#[test]
fn the_select_target_messages_step_clamp_and_are_always_taken() {
    for h in Cycle::ALL {
        let (w, _, _) = targeting_world();
        let rule = h.rule();
        let cs = [passing(rule, 1, 300), passing(rule, 2, 100), passing(rule, 3, 200)];
        // The screen order is 2, 3, 1.
        let cases: [(Option<u32>, u32); 5] = if h.step() > 0 {
            [(None, 2), (Some(1), 1), (Some(2), 3), (Some(3), 1), (Some(99), 2)]
        } else {
            [(None, 2), (Some(1), 3), (Some(2), 2), (Some(3), 2), (Some(99), 2)]
        };
        for (before, after) in cases {
            let mut selected = before;
            let mut named = false;
            let answer = h.run(&w, &cs, &mut selected, |o| {
                named = true;
                o.tag.clone()
            });
            assert_eq!(selected, Some(after), "{h:?} from {before:?}: {}", h.at());
            assert_eq!(
                answer.is_none(),
                before == Some(after),
                "{h:?} from {before:?}: {}",
                h.at()
            );
            assert!(
                answer.is_some() || !named,
                "{h:?} from {before:?}: no line for no change"
            );
        }
        let with_creature = [
            passing(rule, 1, 300),
            passing(rule, 2, 100),
            passing(rule, 3, 200),
            creature(4, 250),
        ];
        for before in [None, Some(1), Some(2), Some(3), Some(4), Some(99)] {
            let mut selected = before;
            let expected = step_sorted_target(&with_creature, rule, before, h.step());
            h.run(&w, &with_creature, &mut selected, tag);
            assert_eq!(selected, expected, "{h:?} from {before:?}: {}", h.at());
        }
        // The next usable object's handler (0x0070F566): one to the right every time, the leftmost from none, a
        // creature or a gone id, the rightmost from itself.
        if rule == TargetRule::Usable && h.step() > 0 {
            for (before, after) in [
                (None, 2),
                (Some(1), 1),
                (Some(2), 3),
                (Some(3), 1),
                (Some(4), 2),
                (Some(99), 2),
            ] {
                let mut selected = before;
                h.run(&w, &with_creature, &mut selected, tag);
                assert_eq!(selected, Some(after), "{h:?} from {before:?}: {}", h.at());
            }
        }
    }
}

/// Each handler's rule (0x0070BFA0 `IsCreatureTargetCandidate`, 0x0070EF20 `IsHostileTargetCandidate`, 0x0070EFA0
/// `IsUsableObjectCandidate`) is the candidate test: an object failing the rule's own head, hidden (+0x23C),
/// unselectable, far or off screen between the current target and the next is passed over, and at the radius is
/// within it. The hostile rule offers a non-creature with an action whatever its type; the usable rule passes over
/// a creature with one (0x0070EFC2).
#[test]
fn the_select_target_messages_offer_only_the_rules_candidates() {
    for h in Cycle::ALL {
        let (w, _, _) = targeting_world();
        let (rule, step) = (h.rule(), h.step());
        let c = |id: u32, x: i32| passing(rule, id, at_x(step, x));
        let mut head = c(10, 110);
        match rule {
            TargetRule::Creature => head.is_creature = false,
            TargetRule::Hostile | TargetRule::Usable => head.has_primary_action = false,
        }
        let mut hidden = c(11, 120);
        hidden.flag_23c = false;
        let mut unselectable = c(12, 130);
        unselectable.selectable = false;
        let mut far = c(13, 140);
        far.distance_to_camera = TARGET_RADIUS + 1.0;
        let mut off = c(14, 150);
        off.on_screen = false;
        let mut edge = c(15, 400);
        edge.distance_to_camera = TARGET_RADIUS;
        let offered = match rule {
            TargetRule::Hostile => Candidate {
                is_creature: false,
                ..c(3, 200)
            },
            TargetRule::Creature | TargetRule::Usable => c(3, 200),
        };
        let mut cs = vec![c(2, 100), head, hidden, unselectable, far, off, offered, edge];
        if rule == TargetRule::Usable {
            cs.push(creature(9, at_x(step, 105)));
        }
        let mut selected = Some(2);
        h.run(&w, &cs, &mut selected, tag);
        assert_eq!(selected, Some(3), "{h:?}: {}", h.at());
        h.run(&w, &cs, &mut selected, tag);
        assert_eq!(selected, Some(15), "{h:?}: at the radius is within it: {}", h.at());
    }
}

/// With no candidates `StepSortedTarget` gives -1 and `SelectTarget(-1)` clears the selection, a change with no
/// line; none to none changes nothing.
#[test]
fn the_select_target_messages_with_no_candidates_select_none() {
    for h in Cycle::ALL {
        let (w, _, pending) = targeting_world();
        let mut rejected = passing(h.rule(), pending, 100);
        match h.rule() {
            TargetRule::Creature => rejected.distance_to_camera = TARGET_RADIUS + 1.0,
            TargetRule::Hostile => rejected.has_primary_action = false,
            TargetRule::Usable => rejected.is_creature = true,
        }
        let mut selected = Some(pending);
        let answer = h.run(&w, &[rejected], &mut selected, tag);
        assert_eq!(answer, Some(None), "{h:?}: {}", h.at());
        assert_eq!(selected, None, "{h:?}: {}", h.at());
        let answer = h.run(&w, &[], &mut selected, tag);
        assert_eq!(answer, None, "{h:?}: none to none changes nothing");
    }
}

/// 0x0070D0D6 .. 0x0070D10C: a new target that is there sends the console its name and [`TARGETED`].
#[test]
fn the_select_target_messages_send_the_new_targets_line() {
    for h in Cycle::ALL {
        let (w, hero, pending) = targeting_world();
        let (rule, step) = (h.rule(), h.step());
        let cs = [
            passing(rule, hero, at_x(step, 100)),
            passing(rule, pending, at_x(step, 200)),
        ];
        let mut selected = Some(hero);
        let answer = h.run(&w, &cs, &mut selected, tag);
        assert_eq!(answer, Some(Some(format!("p{TARGETED}"))), "{h:?}: {}", h.at());
        assert_eq!(selected, Some(pending), "{h:?}: {}", h.at());
    }
}
