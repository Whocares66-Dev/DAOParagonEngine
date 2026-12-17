use super::*;
use crate::gui::explore_targeting::{TARGET_HOSTILE, test_support::request_of};
use crate::{scripting::value::OBJECT_INVALID, world::state::object::ObjectType};

/// `BeginScriptTargeting` 0x0070BB70: the aim's size is the request's radius (0x00C35F78, FST at 0x0070BBEF) and
/// its length 0 (0x00C35F7C, FST at 0x0070BBF7), whatever the radius. The shape is set to a circle (0x00C35F74 = 1
/// at 0x0070BC06) where the radius does not compare equal to 0: the `JNP` at 0x0070BC04 skips the store on equal
/// alone, so a negative radius and a NaN are circles too; a radius equal to 0 (-0 too) leaves the shape unwritten,
/// the creature's (0) that `ResetAbilityTargeting` set at 0x0070AB9A.
#[test]
fn begin_script_targeting_0x0070bb70_sizes_by_the_radius_with_no_length() {
    for radius in [6.0, 0.5, 0.0] {
        let (_, size, length) = request_of(radius).begin_script_targeting();
        assert_eq!(size, radius);
        assert_eq!(length, 0.0);
    }
    for radius in [6.0, -1.0, f32::NAN] {
        assert_eq!(
            request_of(radius).begin_script_targeting().0,
            AimShape::Circle,
            "{radius}"
        );
    }
    for radius in [0.0, -0.0] {
        assert_eq!(
            request_of(radius).begin_script_targeting().0,
            AimShape::Creature,
            "{radius}"
        );
    }
}

/// A request begins the aim in explore and combat alone, as the script command tests the mode before it begins it.
#[test]
fn a_target_is_requested_only_in_explore_or_combat() {
    let mut w = World::default();
    for (mode, taken) in [
        (GameMode::Explore, true),
        (GameMode::Combat, true),
        (GameMode::Dialog, false),
        (GameMode::Gui, false),
    ] {
        w.game_mode_controller_mut().set_mode_for_test(mode);
        w.input_mut().aim.end();
        let current = w.game_mode_controller().mode();
        assert_eq!(
            w.input_mut()
                .aim
                .request_target(current, 1, 4, 0.0, 1001, 2, String::new()),
            taken,
            "{mode:?}"
        );
        assert_eq!(w.input().aim.is_in_targeting_mode(), taken);
    }
}

/// A world with two creatures in the party, the first selected (controlled), a foe outside it, and a request by the
/// second member (the caller) for event 1001 to the module with the string "tag".
fn with_request() -> (World, u32, u32, u32, ScriptTarget) {
    let mut w = World::default();
    let area = w.module();
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    let other = w.add(ObjectType::Creature, "other", "other", area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, hero, 1);
    crate::game::party::membership::set_follower_state(&mut w, other, 1);
    crate::game::party::selection::set_selection_list(&mut w, &[hero], true);
    let foe = w.add(ObjectType::Creature, "foe", "foe", area, Vec3::new(3.0, 0.0, 0.0));
    let ask = ScriptTarget {
        target_type: TARGET_HOSTILE,
        event: 1001,
        caller: other,
        receiver: area,
        text: "tag".into(),
        size: 0.0,
    };
    (w, hero, other, foe, ask)
}

/// The event `deliver_target_event` 0x0070D8D0 builds from a request, one rule to a bullet:
/// - 0x0070D943: the event's number is the request's (+0x5C).
/// - 0x0070D8F6, 0x0070D939: the creator is the controlled creature when the event is made, not the caller.
/// - 0x0070D96B: the event goes to the request's receiver (+0x64).
/// - 0x0070D946: object 0 is the target as given, OBJECT_INVALID for the ground, and the event's only object.
/// - 0x0070D954: vector 0 is the point alone, with no area and no facing, whatever the target.
/// - 0x0070D959-0x0070D966: a request's string is the event's own script, never a data string; with none there is
///   no own script. The event carries no ints, floats or strings.
#[test]
fn deliver_target_event_0x0070d8d0_builds_the_event_from_the_request() {
    let (mut w, hero, other, foe, ask) = with_request();
    for event in [1001, 1002, 7] {
        let req = ScriptTarget { event, ..ask.clone() };
        assert_eq!(
            req.build_target_event(&w, foe, Vec3::ZERO).kind,
            event,
            "number {event}"
        );
    }
    let to_hero = ScriptTarget {
        receiver: hero,
        ..ask.clone()
    };
    assert_eq!(
        ask.build_target_event(&w, foe, Vec3::ZERO).target,
        ask.receiver,
        "receiver"
    );
    assert_eq!(
        to_hero.build_target_event(&w, foe, Vec3::ZERO).target,
        hero,
        "receiver, another"
    );
    assert_eq!(ask.build_target_event(&w, foe, Vec3::ZERO).data.objects(), vec![foe]);
    assert_eq!(
        ask.build_target_event(&w, OBJECT_INVALID, Vec3::ZERO).data.objects(),
        vec![OBJECT_INVALID],
        "the ground"
    );
    let point = Vec3::new(3.0, 4.0, 5.0);
    for target in [foe, OBJECT_INVALID] {
        let e = ask.build_target_event(&w, target, point);
        assert_eq!(e.data.vectors().len(), 1, "vectors, target {target}");
        assert_eq!(e.data.vectors()[0], point, "vector 0, target {target}");
    }
    let e = ask.build_target_event(&w, foe, Vec3::ZERO);
    assert!(e.data.strings().is_empty());
    assert!(e.data.ints().is_empty());
    assert!(e.data.floats().is_empty());
    assert_eq!(ask.own_script(), Some("tag"));
    let plain = ScriptTarget {
        text: String::new(),
        ..ask
    };
    assert!(plain.own_script().is_none());
    assert!(plain.build_target_event(&w, foe, Vec3::ZERO).data.strings().is_empty());
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), hero);
    assert_eq!(ask.build_target_event(&w, foe, Vec3::ZERO).creator, hero, "creator");
    crate::game::party::selection::set_selection_list(&mut w, &[other], true);
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), other);
    assert_eq!(
        ask.build_target_event(&w, foe, Vec3::ZERO).creator,
        other,
        "creator, another"
    );
    let not_caller = ScriptTarget { caller: foe, ..ask };
    assert_eq!(
        not_caller.build_target_event(&w, foe, Vec3::ZERO).creator,
        other,
        "creator, not the caller"
    );
}
