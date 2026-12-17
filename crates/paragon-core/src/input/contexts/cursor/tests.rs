use super::*;

/// A world with a living controlled hero, a living party member, a living friend, a living foe (another group with
/// a hostile reaction), a dead stranger and a placeable.
struct Cast {
    w: crate::world::World,
    hero: u32,
    member: u32,
    friend: u32,
    foe: u32,
    corpse: u32,
    placeable: u32,
}

fn cast() -> Cast {
    use crate::world::state::object::ObjectType::Creature;
    use crate::world::state::object::ObjectType::Placeable;
    let mut w = crate::world::World::default();
    let hero = w.hero();
    let area = w.place(hero).map_or(0, |o| o.area);
    let at = crate::math::Vec3::ZERO;
    crate::game::party::membership::set_follower_state(&mut w, hero, 1);
    w.party_state_mut().selection.put(&[hero]);
    let member = w.add(Creature, "member", "member", area, at);
    crate::game::party::membership::set_follower_state(&mut w, member, 1);
    let friend = w.add(Creature, "friend", "friend", area, at);
    let foe = w.add(Creature, "foe", "foe", area, at);
    let foe_side = &mut w.standing_mut(foe).unwrap().allegiance;
    foe_side.group = 1;
    foe_side.set_reaction_override(1);
    w.creature_data_mut(foe).hostility.is_hostile = true;
    let corpse = w.add(Creature, "corpse", "corpse", area, at);
    for living in [hero, member, friend, foe] {
        crate::test_support::set_health(&mut w, living, 10.0);
    }
    crate::test_support::set_health(&mut w, corpse, 0.0);
    let placeable = w.add(Placeable, "p", "p", area, at);
    Cast {
        w,
        hero,
        member,
        friend,
        foe,
        corpse,
        placeable,
    }
}

/// The scene builders: each sets one of the cursor's facts.
impl ExploreCursor {
    fn look(self) -> Self {
        Self { look: true, ..self }
    }
    fn drag(self) -> Self {
        Self { dragging: true, ..self }
    }
    fn gui(self) -> Self {
        Self { over_gui: true, ..self }
    }
    fn walkable(self) -> Self {
        Self {
            walkable_ground: true,
            ..self
        }
    }
    fn aimed(self, record: bool, target_type: i32) -> Self {
        Self {
            aim: Some((record, target_type)),
            ..self
        }
    }
    fn over(self, object: u32) -> Self {
        Self {
            object: Some(object),
            ..self
        }
    }
}

fn over(object: u32) -> ExploreCursor {
    ExploreCursor::default().over(object)
}

fn group(w: &crate::world::World, c: ExploreCursor) -> Group {
    explore_update_input_context(w, &c).group
}

/// `UpdateInputContext` 0x00710120's choice of the cursor's group, a row each, over the [`cast`]:
/// - 0x0071015D-0x007101B5: the camera's look is `CursorLookMode`, before the drag, the interface, the aim or the
///   object are asked; 0x007101BA-0x00710215: a drag-select box with no look is `DragSelectMode`.
/// - 0x0071025B-0x007102ED: over the interface with no cursor object, `TargetingModeOverGUI` while aiming, else
///   `CursorOverGUI`; an id with no object counts as none. 0x00710263: over the interface a cursor object (a
///   portrait's creature) decides as it would elsewhere.
/// - 0x00710304-0x007103AD: while aiming, valid when `AimRecordValid` takes the ground record or `ValidTarget` the
///   cursor object, else invalid.
/// - 0x0071082F-0x007108BB: no aim and no object: walkable ground is `CursorOverStaticGeometry`, else
///   `CursorOverNull`.
/// - 0x007103DC-0x00710481: the controlled creature is a party member, a portrait over the interface;
///   0x00710503-0x007105B2: so is a living party member not controlled; 0x0071049B-0x007104E3: any other dead
///   creature is `CursorOverUsableObject`.
/// - 0x007105CB-0x00710674: a living creature outside the party is hostile or friendly by its hostility;
///   0x0071070B-0x007107A1: a placeable is usable with its interactive byte (1 from the constructor).
///
/// The pre-move byte: the look and the drag clear it, and their JMPs to 0x007108EB (at 0x007101B5 and 0x00710215)
/// skip the closing ground test, so they clear it even over walkable ground; an aim clears it, even over walkable
/// ground (0x00710224-0x00710228); otherwise it is cleared unless the ground is walkable (0x007108D2-0x007108E4).
#[test]
fn update_input_context_0x00710120_chooses_the_cursors_group() {
    use crate::gui::explore_targeting::{TARGET_FRIENDLY, TARGET_HOSTILE, TARGET_PLACEABLE};
    use Group as G;
    let c = cast();
    let none = ExploreCursor::default();
    let rows = [
        (
            none.look().drag().gui().over(c.foe).aimed(true, 0),
            G::CursorLookMode,
            true,
        ),
        (none.look().walkable(), G::CursorLookMode, true),
        (none.drag().gui().aimed(true, 0), G::DragSelectMode, true),
        (none.drag().walkable(), G::DragSelectMode, true),
        (none.gui(), G::CursorOverGUI, true),
        (none.gui().walkable(), G::CursorOverGUI, false),
        (none.gui().walkable().aimed(true, 0), G::TargetingModeOverGUI, true),
        (none.gui().walkable().over(9999), G::CursorOverGUI, false),
        (none.gui().over(c.member), G::CursorOverPortrait, true),
        (
            none.gui().over(c.member).aimed(false, TARGET_FRIENDLY),
            G::TargetingModeOverValidTarget,
            true,
        ),
        (none.aimed(true, 0), G::TargetingModeOverValidTarget, true),
        (none.walkable().aimed(true, 0), G::TargetingModeOverValidTarget, true),
        (none.aimed(false, 0), G::TargetingModeOverInvalidTarget, true),
        (
            over(c.placeable).aimed(false, TARGET_PLACEABLE),
            G::TargetingModeOverValidTarget,
            true,
        ),
        (
            over(c.placeable).aimed(false, TARGET_HOSTILE),
            G::TargetingModeOverInvalidTarget,
            true,
        ),
        (
            over(c.placeable).aimed(true, TARGET_HOSTILE),
            G::TargetingModeOverValidTarget,
            true,
        ),
        (none.walkable(), G::CursorOverStaticGeometry, false),
        (none, G::CursorOverNull, true),
        (over(c.hero), G::CursorOverPartyMember, true),
        (over(c.hero).gui(), G::CursorOverPortrait, true),
        (over(c.member), G::CursorOverPartyMember, true),
        (over(c.corpse), G::CursorOverUsableObject, true),
        (over(c.foe), G::CursorOverHostileNPC, true),
        (over(c.friend), G::CursorOverFriendlyNPC, true),
        (over(c.placeable), G::CursorOverUsableObject, true),
    ];
    for (cursor, group, disarm) in rows {
        let context = explore_update_input_context(&c.w, &cursor);
        assert_eq!(context, CursorContext { group, disarm }, "{cursor:?}");
    }
}

/// 0x007103DC-0x00710481: the controlled creature is a party member even dead; 0x0071049B-0x007104E3: any other
/// dead creature is `CursorOverUsableObject`, a party member too.
#[test]
fn update_input_context_0x00710120_the_controlled_creature_is_a_party_member_even_dead() {
    let mut c = cast();
    crate::test_support::set_health(&mut c.w, c.hero, 0.0);
    crate::test_support::set_health(&mut c.w, c.member, 0.0);
    assert_eq!(group(&c.w, over(c.hero)), Group::CursorOverPartyMember);
    assert_eq!(group(&c.w, over(c.member)), Group::CursorOverUsableObject);
}

/// `SelectPartyMemberUnderCursorMessage` (0x0070C0B0) is bound only under the party contexts 0x00710120 gives: the
/// controlled creature even dead, a living member; not a dead member, a stranger, a corpse or a placeable.
#[test]
fn select_party_member_under_cursor_0x0070c0b0_is_reached_over_the_party_contexts_only() {
    let mut c = cast();
    for id in [c.hero, c.member] {
        assert!(is_cursor_party_member(&c.w, id), "{id}");
        assert_eq!(group(&c.w, over(id)), Group::CursorOverPartyMember);
    }
    for id in [c.friend, c.foe, c.corpse, c.placeable] {
        assert!(!is_cursor_party_member(&c.w, id), "{id}");
    }
    crate::test_support::set_health(&mut c.w, c.member, 0.0);
    assert!(
        !is_cursor_party_member(&c.w, c.member),
        "a dead member is a usable object"
    );
    crate::test_support::set_health(&mut c.w, c.hero, 0.0);
    assert!(
        is_cursor_party_member(&c.w, c.hero),
        "the controlled creature, even dead"
    );
}

/// While a creature's cached IsHostile attribute is clear, the explore mode's input context shall take it as a
/// friendly creature even where its group has turned hostile since; with the attribute set, as a hostile one.
/// [UpdateInputContext 0x00710120: the reads of +0x4E8 at 0x007105C0 and 0x00710621]
#[test]
fn the_cursors_context_reads_the_creatures_cached_hostile_attribute() {
    let mut c = cast();
    let controlled = crate::game::party::selection::controlled(c.w.party_state());
    let cached = |w: &mut crate::world::World, id: u32, hostile: bool| {
        w.creature_data_mut(id).hostility.is_hostile = hostile;
    };
    cached(&mut c.w, c.foe, false);
    assert!(
        crate::game::combat::hostile_to(&c.w, controlled, c.foe),
        "hostile as worked out now"
    );
    assert_eq!(group(&c.w, over(c.foe)), Group::CursorOverFriendlyNPC);
    cached(&mut c.w, c.friend, true);
    assert!(!crate::game::combat::hostile_to(&c.w, controlled, c.friend));
    assert_eq!(group(&c.w, over(c.friend)), Group::CursorOverHostileNPC);
}

/// 0x0071070B-0x007107A1: a placeable without its interactive byte is nothing. 0x007106C2, 0x007107A6, 0x007107EF:
/// an object neither a creature nor a placeable is `CursorOverNull`, walkable ground or not.
#[test]
fn update_input_context_0x00710120_a_placeable_not_interactive_and_any_other_object_are_null() {
    use crate::world::state::object::ObjectType;
    let mut c = cast();
    c.w.standing_mut(c.placeable).unwrap().interaction.interactive = false;
    assert_eq!(group(&c.w, over(c.placeable)), Group::CursorOverNull);
    let area = c.w.module();
    for kind in [ObjectType::Item, ObjectType::Trigger] {
        let id = c.w.add(kind, "o", "o", area, crate::math::Vec3::ZERO);
        assert_eq!(group(&c.w, over(id).walkable()), Group::CursorOverNull);
    }
}

/// 0x007108D2-0x007108E4: after any choice but the look and the drag, the byte is cleared unless the ground is
/// walkable; it is never set.
#[test]
fn update_input_context_0x00710120_closes_by_clearing_the_byte_off_walkable_ground() {
    let c = cast();
    for object in [None, Some(c.foe), Some(c.placeable)] {
        for over_gui in [false, true] {
            let scene = ExploreCursor {
                over_gui,
                object,
                ..Default::default()
            };
            assert!(explore_update_input_context(&c.w, &scene).disarm);
            assert!(!explore_update_input_context(&c.w, &scene.walkable()).disarm);
        }
    }
}

/// GameMode::UpdateInputContext (0x00694730) activates CursorOverGUI on entry
/// and deactivates just that group on exit. Activate (0x00890CA0) skips a pushed
/// group, and Deactivate (0x00890DB0) leaves a different group in the slot.
#[test]
fn only_the_gui_cursor_group_follows_the_pointer_outside_explore() {
    use Group::{CursorOverFriendlyNPC as Friendly, CursorOverGUI as Gui, CursorOverHostileNPC as Hostile};
    for (before, pushed, over, after) in [
        (None, false, true, Some(Gui)),
        (Some(Hostile), false, true, Some(Gui)),
        (Some(Friendly), true, true, Some(Friendly)),
        (Some(Gui), false, false, None),
        (Some(Hostile), false, false, Some(Hostile)),
        (None, false, false, None),
    ] {
        let mut modes = InputModes::default();
        if let Some(group) = before {
            modes.activate(Slot::Cursor, group);
        }
        if pushed {
            modes.push(Gui);
        }
        update_input_context(&mut modes, over);
        assert_eq!(modes.slot(Slot::Cursor), after.map(Into::into), "{before:?} {over}");
        assert_eq!(modes.is_pushed(Gui), pushed);
    }
}

/// Only the cursor's slot is touched: the game mode's and the interface's slots and the set stay as they were.
#[test]
fn update_input_context_0x00694730_touches_only_the_cursor_slot() {
    for over in [true, false] {
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeDialog);
        modes.activate(Slot::Interface, Group::CursorOverGUI);
        modes.push(Group::PostCutsceneInputFilter);
        update_input_context(&mut modes, over);
        assert_eq!(modes.slot(Slot::GameMode), Some(Group::GameModeDialog.into()));
        assert_eq!(modes.slot(Slot::Interface), Some(Group::CursorOverGUI.into()));
        assert!(modes.is_pushed(Group::PostCutsceneInputFilter));
    }
}
