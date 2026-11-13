//! The world's placeables as the scripts and the pick meet them: a body bag's personal space (`CCPlaceable::GetBodyBagPersonalSpace`
//! 0x0074CC30), the end of a placeable's animation (`OnAnimEventAnimationDone` 0x0074D200), its state change
//! (`ForScript_SetPlaceableState` 0x0074F9D0), what the pick asks (`IsUsableNow` 0x00750F90) and the door a placeable is
//! (`SetLocation` 0x00750B10), and what the pointer meets (`CCCreature::CanPerformPlaceableAction` 0x006A8860).

mod common;

use paragon_core::script_commands::SET_PLACEABLE_STATE;
use std::sync::Arc;

use common::world;
use paragon_core::{
    Data, Functions, Machine, ObjectType, Op, PLACEABLE_STATE, PLACEABLE_TRANSITION, PlaceableTransition, Script,
    Value, World, can_perform_placeable_action, destroy, is_usable_now, placeable_animation_done,
};

/// A host with the tables these rules read: apr_base's PerSpace of row 7 (0.5), placeable_types' RemoveWhenDead of row 5, a state
/// controller of three states for appearance 1 and none for the others, and the transition [0][1] of appearance 1 not looping,
/// [1][2] looping.
struct Rows;

impl Data for Rows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column) {
            (93, "RemoveWhenDead") => Some(i32::from(row == 5)),
            (0, "Type") => Some(i32::from(row == 21)),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        (table == 2 && column == "PerSpace" && row == 7).then_some(0.5)
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
        (appearance == 1 && (0..3).contains(&state)).then_some([1, 0, 0, 0, 0, 0, 0])
    }
    fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
        (appearance == 1).then_some(3)
    }
    fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
        (appearance == 1).then_some(())?;
        match (from, to) {
            (0, 1) => Some(PlaceableTransition {
                animation: 20,
                tree_loops: Some(false),
            }),
            // No tree: the animation table's Type bit 0 decides (row 21 has it).
            (1, 2) => Some(PlaceableTransition {
                animation: 21,
                tree_loops: None,
            }),
            _ => None,
        }
    }
}

/// A script command run with the host's tables, as a script's ACTION runs it.
fn call_with(w: &mut World, command: u16, args: &[Value]) {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let mut f = Functions::new(w);
    f.data = Some(&Rows);
    machine.run(&script, &mut f).unwrap();
}

/// A placeable of an appearance, in a world.
fn placeable(w: &mut World, area: u32, appearance: i32) -> u32 {
    let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    w.get_mut(p).unwrap().appearance = appearance;
    p
}

/// `GetBodyBagPersonalSpace` (0x0074CC30): the out-float starts at 0.0 (`FLDZ`, 0x0074CC4D) and the apr_base lookup writes it
/// only on a hit, so a row with no cell, or no tables, gives 0.0 and not a creature's own personal-space fallback.
#[test]
fn get_get_body_bag_personal_space_0x0074cc30_is_zero_where_the_cell_is_missing() {
    assert_eq!(paragon_core::doors::get_body_bag_personal_space(Some(&Rows), 7), 0.5);
    assert_eq!(paragon_core::doors::get_body_bag_personal_space(Some(&Rows), 8), 0.0);
    assert_eq!(paragon_core::doors::get_body_bag_personal_space(None, 7), 0.0);
}

/// Fixture: the world time (seconds) the animation ends at.
const ANIMATION_DONE_AT: f64 = 10.0;
/// The delay of the destroy the animation's end asks for: 3000 ms (0x0074D200, the slot 0x198 call).
const REMOVAL_DELAY_MS: f64 = 3000.0;

/// `OnAnimEventAnimationDone` (0x0074D200) clears the transition byte (+0x6CC); with health at or below 0 on a type removed when
/// dead it fades the placeable and asks slot 0x198 for a destroy in 3000 ms, which does nothing where one is pending: the first
/// deadline stands.
#[test]
fn on_anim_event_animation_done_0x0074d200_clears_the_byte_and_keeps_the_first_destroy() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, 5);
    w.get_mut(p).unwrap().state.insert(PLACEABLE_TRANSITION, 1);
    w.get_mut(p).unwrap().state.insert("health", 0);
    w.now = ANIMATION_DONE_AT;
    placeable_animation_done(&mut w, Some(&Rows), p);
    assert!(!w.get(p).unwrap().state.contains_key(PLACEABLE_TRANSITION));
    assert_eq!(
        destroy::due_at(&w, p),
        Some(ANIMATION_DONE_AT + REMOVAL_DELAY_MS / f64::from(paragon_core::MS_PER_SECOND))
    );
    w.now = ANIMATION_DONE_AT + 1.0;
    placeable_animation_done(&mut w, Some(&Rows), p);
    assert_eq!(
        destroy::due_at(&w, p),
        Some(ANIMATION_DONE_AT + REMOVAL_DELAY_MS / f64::from(paragon_core::MS_PER_SECOND))
    );
    // Alive, or of a type that stays: no destroy.
    let alive = placeable(&mut w, area, 5);
    w.get_mut(alive).unwrap().state.insert("health", 4);
    placeable_animation_done(&mut w, Some(&Rows), alive);
    assert!(!w.get(alive).unwrap().destroy_pending);
    let stays = placeable(&mut w, area, 6);
    w.get_mut(stays).unwrap().state.insert("health", 0);
    placeable_animation_done(&mut w, Some(&Rows), stays);
    assert!(!w.get(stays).unwrap().destroy_pending);
}

/// `ForScript_SetPlaceableState` (0x0074F9D0): with no state controller (+0x654 null) it does nothing; a state at or past the
/// table's count is stored as 0 (0x0074FAEA); a transition animation that does not loop sets the transition byte (+0x6CC), which
/// keeps the pick off the placeable (`IsUsableNow`, 0x00750F90), and one that loops clears it.
#[test]
fn set_placeable_state_0x0074f9d0_needs_a_controller_clamps_the_state_and_marks_the_transition() {
    let (mut w, area) = world();
    let bare = placeable(&mut w, area, 9);
    call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(bare), Value::Int(1)]);
    assert!(
        !w.get(bare).unwrap().state.contains_key(PLACEABLE_STATE),
        "no controller: nothing"
    );

    let door = placeable(&mut w, area, 1);
    call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(door), Value::Int(1)]);
    assert_eq!(w.get(door).unwrap().state.get(PLACEABLE_STATE), Some(&1));
    assert!(!is_usable_now(w.get(door).unwrap()), "transition [0][1] does not loop");
    call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(door), Value::Int(2)]);
    assert!(is_usable_now(w.get(door).unwrap()), "transition [1][2] loops");

    call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(door), Value::Int(7)]);
    assert_eq!(
        w.get(door).unwrap().state.get(PLACEABLE_STATE),
        Some(&0),
        "past the count"
    );
}

/// `IsUsableNow` (0x00750F90) is the interactive byte with the transition byte clear.
#[test]
fn is_usable_now_0x00750f90_needs_the_transition_byte_clear() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, 1);
    assert!(is_usable_now(w.get(p).unwrap()));
    w.get_mut(p).unwrap().state.insert("interactive", 0);
    assert!(!is_usable_now(w.get(p).unwrap()));
    w.get_mut(p).unwrap().state.insert("interactive", 1);
    w.get_mut(p).unwrap().state.insert(PLACEABLE_TRANSITION, 1);
    assert!(!is_usable_now(w.get(p).unwrap()));
}

/// `CCPlaceable::SetLocation` (0x00750B10) registers a door where the RoomIDs are not both -1 and differ (0x00750C19: one may be
/// -1), scanning every state of the controller for a BlockVis (0x00750BE5), not the first eight.
#[test]
fn set_location_0x00750b10_registers_a_door_by_its_rooms_and_every_state() {
    use paragon_core::room_rules::door_of;
    let (mut w, area) = world();
    let p = placeable(&mut w, area, 90);
    // Only state 10 blocks sight, past the eight the port once scanned; the table has 12 states.
    let blocks = |_: i32, s: i32| (s < 12).then_some(s == 10);
    let rooms = |w: &mut World, a: i32, b: i32| {
        let o = w.get_mut(p).unwrap();
        o.state.insert(paragon_core::room_rules::ROOM_1, a);
        o.state.insert(paragon_core::room_rules::ROOM_2, b);
    };
    rooms(&mut w, 7, 3);
    assert!(door_of(w.get(p).unwrap(), blocks).is_some(), "state 10 blocks");
    rooms(&mut w, 7, -1);
    assert!(door_of(w.get(p).unwrap(), blocks).is_some(), "one room of -1");
    rooms(&mut w, -1, -1);
    assert!(door_of(w.get(p).unwrap(), blocks).is_none(), "both -1");
    rooms(&mut w, 4, 4);
    assert!(door_of(w.get(p).unwrap(), blocks).is_none(), "the same room");
}

/// A creature outside the party (its own backpack), a locked placeable needing a key tagged `key`, and the Unlock action (3).
fn lock() -> (World, u32, u32) {
    let mut w = World::default();
    let creature = w.add(ObjectType::Creature, "c", "c", w.module(), [0.0; 3]);
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), [0.0; 3]);
    let o = w.get_mut(chest).unwrap();
    o.state.insert("key_required", 1);
    o.strings.insert("key_tag", "key".into());
    (w, creature, chest)
}

/// 0x006A8860: an action but Unlock (3) is always enabled (0x006A8875); an Unlock needs the key in the backpack (0x006A88CD) when
/// the creature may not pick the lock; the key's tag is compared as it stands, an empty one too.
#[test]
fn can_perform_placeable_action_0x006a8860_an_unlock_needs_the_key_or_the_skill() {
    let (mut w, creature, chest) = lock();
    assert!(can_perform_placeable_action(&mut w, None, creature, chest, 1));
    assert!(!can_perform_placeable_action(&mut w, None, creature, chest, 3));
    let key = w.add(ObjectType::Item, "key", "key", w.module(), [0.0; 3]);
    w.get_mut(creature).unwrap().inventory.push(key);
    assert!(can_perform_placeable_action(&mut w, None, creature, chest, 3));
    // No key tag at all is the empty tag: an item with an empty tag opens it.
    w.get_mut(chest).unwrap().strings.remove("key_tag");
    assert!(!can_perform_placeable_action(&mut w, None, creature, chest, 3));
    let blank = w.add(ObjectType::Item, "", "blank", w.module(), [0.0; 3]);
    w.get_mut(creature).unwrap().inventory.push(blank);
    assert!(can_perform_placeable_action(&mut w, None, creature, chest, 3));
}

/// 0x006A8860 (0x006A88AA): a placeable needing no key (+0x5E4 clear), its lock under 10000, and a creature that knows
/// HIDDEN_ROGUE (0xFB4) needs no key.
#[test]
fn can_perform_placeable_action_0x006a8860_hidden_rogue_picks_a_light_lock() {
    let (mut w, creature, chest) = lock();
    w.get_mut(chest).unwrap().state.insert("key_required", 0);
    w.get_mut(chest).unwrap().state.insert("pick_lock_level", 30);
    assert!(!can_perform_placeable_action(&mut w, None, creature, chest, 3));
    w.get_mut(creature).unwrap().abilities.add_ability(0xFB4);
    assert!(can_perform_placeable_action(&mut w, None, creature, chest, 3));
    w.get_mut(chest).unwrap().state.insert("pick_lock_level", 10_000);
    assert!(!can_perform_placeable_action(&mut w, None, creature, chest, 3));
}

// Contracts of `CCObject::ReadFields` 0x0069AAD0 on an `.are` instance's reaction block, through core's public API.
mod object_read_fields {
    use paragon_core::area_rules::{InstanceReactions, LAST_HOSTILE_ACTOR};

    /// 0x0069B0CB: a field the instance has replaces the object's value; one it lacks leaves it. The override pair is the
    /// `reaction_override` state (present while overridden, its value the hostility).
    #[test]
    fn read_fields_0x0069b0cb_reaction_override_and_last_hostile_actor() {
        let (mut w, area) = super::common::world();
        let c = super::common::creature(&mut w, area, 1, [0.0; 3]);
        w.read_instance_reactions(c, &InstanceReactions::default());
        assert!(!w.get(c).unwrap().state.contains_key("reaction_override"));
        assert!(!w.get(c).unwrap().state.contains_key(LAST_HOSTILE_ACTOR));

        w.read_instance_reactions(
            c,
            &InstanceReactions {
                last_hostile_actor: Some(7),
                group_overridden: Some(1),
                group_force_hostile: Some(1),
                ..Default::default()
            },
        );
        let o = w.get(c).unwrap();
        assert_eq!(o.state.get(LAST_HOSTILE_ACTOR), Some(&7));
        assert_eq!(o.state.get("reaction_override"), Some(&1));

        // An instance without the three leaves them.
        w.read_instance_reactions(c, &InstanceReactions::default());
        assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&1));

        // Overridden 0 takes the override off.
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                group_overridden: Some(0),
                ..Default::default()
            },
        );
        assert!(!w.get(c).unwrap().state.contains_key("reaction_override"));
    }

    /// 0x0069B0B1: each EventListeners record is appended with its ids.
    #[test]
    fn read_fields_0x0069b0b1_event_listeners_are_registered() {
        let (mut w, area) = super::common::world();
        let c = super::common::creature(&mut w, area, 1, [0.0; 3]);
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                listeners: vec![(3, vec![11, 12]), (4, vec![13])],
                ..Default::default()
            },
        );
        assert_eq!(w.listeners_of(c, 3), [11, 12]);
        assert_eq!(w.listeners_of(c, 4), [13]);
    }

    /// Fixture: the template's own event script, the value an instance may override.
    const TEMPLATE_SCRIPT: &str = "template_core";
    /// Fixture: the instance's event script.
    const INSTANCE_SCRIPT: &str = "instance_core";
    /// Fixture: the template's group.
    const TEMPLATE_GROUP: i32 = 3;
    /// Fixture: the instance's group.
    const INSTANCE_GROUP: u32 = 5;
    /// Fixture: an event type the template has switched off.
    const TEMPLATE_OFF: i32 = 7;
    /// Fixture: an event type the instance's EnabledEvents adds.
    const INSTANCE_OFF: i32 = 9;
    /// Fixture: the instance's AI level.
    const INSTANCE_AI_LEVEL: i32 = 2;

    /// `CCObject::ReadFields` 0x0069AAD0 over a loaded template: a field the instance lacks keeps the template's; one it has
    /// replaces it (EventScript only where not empty, 0x0069ADD4; IsDestroyable, Plot, Immortal, GroupId); the EnabledEvents
    /// are inserted in the object's switched-off set beside the template's (CALL 0x00600F00 at 0x0069AF5F); a written
    /// AILevel is stored and locked (0x0069B18B, 0x0069B18D); the Conversation is lowered (0x0069B21F).
    #[test]
    fn read_fields_0x0069aad0_instance_values_override_the_templates() {
        let (mut w, area) = super::common::world();
        let c = super::common::creature(&mut w, area, 1, [0.0; 3]);
        {
            let o = w.get_mut(c).unwrap();
            o.script = TEMPLATE_SCRIPT.into();
            o.state.insert("plot", 1);
            o.state.insert("group", TEMPLATE_GROUP);
            o.disabled_events.insert(TEMPLATE_OFF);
            o.strings.insert("dialog", "template_dlg".into());
        }
        // An instance with none of the fields leaves every one the template's.
        w.read_instance_reactions(c, &InstanceReactions::default());
        let o = w.get(c).unwrap();
        assert_eq!(o.script, TEMPLATE_SCRIPT);
        assert_eq!(o.state.get("plot"), Some(&1));
        assert_eq!(o.state.get("group"), Some(&TEMPLATE_GROUP));
        assert_eq!(o.strings.get("dialog").map(String::as_str), Some("template_dlg"));
        assert!(!o.state.contains_key("ai_level_lock"));

        // An empty EventScript is no override.
        w.read_instance_reactions(
            c,
            &InstanceReactions {
                event_script: Some(String::new()),
                ..Default::default()
            },
        );
        assert_eq!(w.get(c).unwrap().script, TEMPLATE_SCRIPT);

        w.read_instance_reactions(
            c,
            &InstanceReactions {
                event_script: Some(INSTANCE_SCRIPT.into()),
                is_destroyable: Some(false),
                plot: Some(false),
                immortal: Some(1),
                enabled_events: vec![INSTANCE_OFF],
                group_id: Some(INSTANCE_GROUP),
                ai_level: Some(INSTANCE_AI_LEVEL),
                conversation: Some("Instance_DLG".into()),
                ..Default::default()
            },
        );
        let o = w.get(c).unwrap();
        assert_eq!(o.script, INSTANCE_SCRIPT);
        assert!(!o.destroyable());
        assert_eq!(o.state.get("plot"), Some(&0));
        assert_eq!(o.state.get("immortal"), Some(&1));
        assert!(o.disabled_events.contains(&TEMPLATE_OFF) && o.disabled_events.contains(&INSTANCE_OFF));
        assert_eq!(o.state.get("group"), Some(&(INSTANCE_GROUP as i32)));
        assert_eq!(paragon_core::ai_level(&w, c), INSTANCE_AI_LEVEL);
        assert_eq!(o.state.get("ai_level_lock"), Some(&1));
        assert_eq!(o.strings.get("dialog").map(String::as_str), Some("instance_dlg"));
        assert_eq!(o.state.get("has_conversation"), Some(&1));
    }
}

// A creature's controller turned off (`CCCreature::DisableControllerCollision` 0x006A0DF0).
mod controller {
    use super::common::{creature, world};
    use paragon_core::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT, disable_controller_collision, obstacles};
    use paragon_core::{Functions, ObjectType};
    use std::collections::HashMap;

    /// `Controller::move` (0x10005FC0) meets the controllers of the mover's own scene: the area's creatures (`SceneCreatures`,
    /// kept by the frame's rebuild and joined by a creature made since), and no other object of the world.
    #[test]
    fn obstacles_are_the_scenes_creatures() {
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, [0.0; 3]);
        let met = |w: &mut paragon_core::World| {
            let f = Functions::new(w);
            obstacles(&f, walker, &HashMap::new(), [1.0, 0.0])
                .iter()
                .map(|(at, _)| *at)
                .collect::<Vec<_>>()
        };
        // A creature made in the area is in its scene at once, before any rebuild.
        creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
        assert!(met(&mut w).contains(&[1.0, 0.0, 0.0]));
        // A placeable beside it is no creature of the scene.
        /// Fixture: where the placeable stands, within the walker's reach.
        const PLACEABLE_AT: [f32; 3] = [1.5, 0.0, 0.0];
        w.add(paragon_core::ObjectType::Placeable, "p", "p", area, PLACEABLE_AT);
        paragon_core::rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| paragon_core::RoomMask::ALL);
        let after = met(&mut w);
        assert!(after.contains(&[1.0, 0.0, 0.0]));
        assert!(!after.contains(&PLACEABLE_AT));
    }

    /// The death clip's event 0x23 (and `Fly`) set the interaction count to 0 (0x0069EBB0: the controller is EXCLUDEd) and the
    /// manual placement flag (0x006A0E02): the creature is no obstacle in another's sweep, and is placed plainly.
    #[test]
    fn disable_controller_collision_excludes_the_controller_and_sets_manual_placement_0x006a0e02() {
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, [0.0; 3]);
        let other = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
        let blocking = |w: &mut paragon_core::World| {
            paragon_core::rebuild_creature_trees(w, &|_, _, _| true, &|_, _| paragon_core::RoomMask::ALL);
            let f = Functions::new(w);
            obstacles(&f, walker, &HashMap::new(), [1.0, 0.0]).len()
        };
        super::common::set_health(&mut w, other, 10.0);
        // The world's own hero is shown and has a controller too (nothing reads health: only the visible byte and the count).
        let before = blocking(&mut w);
        assert_eq!(before, 2);
        assert!(!w.get(other).unwrap().state.contains_key(MANUAL_PLACEMENT));
        disable_controller_collision(&mut w, other);
        assert_eq!(w.get(other).unwrap().state[INTERACTION_COUNT], 0);
        assert_eq!(w.get(other).unwrap().state[MANUAL_PLACEMENT], 1);
        assert_eq!(blocking(&mut w), before - 1);
        // A placeable has no controller: nothing is set.
        let door = w.add(ObjectType::Placeable, "d", "d", area, [2.0, 0.0, 0.0]);
        disable_controller_collision(&mut w, door);
        assert!(!w.get(door).unwrap().state.contains_key(MANUAL_PLACEMENT));
    }

    /// `CCCreature::ApplyControllerInteraction` (0x0069EB60): INCLUDE where the count's low byte is not 0 (the byte
    /// `SetControllerInteractionCount` 0x0069EBB0 passes, tested at 0x0069EB6E) and the creature is shown (+0x1AC, 0x0069EB77),
    /// applied when the count is set and when `SetVisible` refreshes it (0x006AA8DD); each sweep reads the flag so applied.
    #[test]
    fn apply_controller_interaction_0x0069eb60_takes_the_counts_low_byte_and_the_shown_byte_when_applied() {
        use paragon_core::movement::set_controller_interaction_count;
        /// Fixture: a count whose low byte is 0.
        const LOW_BYTE_ZERO: i32 = 0x100;
        /// Fixture: a count below 0, whose low byte is 0xFF.
        const NEGATIVE: i32 = -1;
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, [0.0; 3]);
        let other = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
        let meets_other = |w: &mut paragon_core::World| {
            let f = Functions::new(w);
            let at = f.world.get(other).unwrap().position;
            obstacles(&f, walker, &HashMap::new(), [1.0, 0.0])
                .iter()
                .any(|(feet, _)| *feet == at)
        };
        assert!(meets_other(&mut w));
        set_controller_interaction_count(&mut w, other, LOW_BYTE_ZERO);
        assert!(!meets_other(&mut w));
        set_controller_interaction_count(&mut w, other, NEGATIVE);
        assert!(meets_other(&mut w));
        // Hidden through SetVisible, the flag is applied again: EXCLUDE; shown again, INCLUDE.
        paragon_core::set_visible(&mut w, other, false, 0.0, 0.0);
        assert!(!meets_other(&mut w));
        paragon_core::set_visible(&mut w, other, true, 0.0, 0.0);
        assert!(meets_other(&mut w));
    }

    /// apr_base rows for the decay behaviour of an appearance: 2 for appearance 2, else 0.
    struct Decay;

    impl paragon_core::Data for Decay {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
            Some(if appearance == 2 { 2 } else { 0 })
        }
    }

    /// A dead creature is placed plainly where `CreatePhysicsController` builds no capsule (0x006B1ED0: dead with a decay behaviour
    /// other than 2, `CMP EAX, 2` at 0x006B1F36) or once its event set the manual placement flag (0x006A0E02); one of decay behaviour 2
    /// keeps its capsule until then, and one alive is never placed plainly.
    #[test]
    fn plain_placed_follows_the_capsule_condition_0x006b1f36() {
        let (mut w, area) = world();
        let corpse = creature(&mut w, area, 0, [3.0, 0.0, 0.0]);
        let kept = creature(&mut w, area, 0, [4.0, 0.0, 0.0]);
        let alive = creature(&mut w, area, 0, [5.0, 0.0, 0.0]);
        for c in [corpse, kept, alive] {
            super::common::set_health(&mut w, c, if c == alive { 10.0 } else { 0.0 });
        }
        w.get_mut(kept).unwrap().appearance = 2;
        let d = Decay;
        assert!(paragon_core::movement::plain_placed(&mut w, Some(&d), corpse));
        assert!(
            !paragon_core::movement::plain_placed(&mut w, Some(&d), kept),
            "decay 2: the capsule stays"
        );
        assert!(!paragon_core::movement::plain_placed(&mut w, Some(&d), alive));
        disable_controller_collision(&mut w, kept);
        assert!(
            paragon_core::movement::plain_placed(&mut w, Some(&d), kept),
            "+0x420 set"
        );
    }
}

// A pooled creature taken for a created object (`CCCreature::ResetPooledCreature` 0x006AB900, from `CCArea::CreateObject` and the CREATEOBJECT handler).
mod pooled_creature {
    use super::common::world;
    use paragon_core::{Functions, Location, ObjectType};

    /// A pool of one parked creature of team 2 in the hero's area, the hero its controlled creature.
    fn pooled_world() -> (paragon_core::World, u32, u32) {
        let (mut w, area) = world();
        let hero = w.hero();
        paragon_core::select(&mut paragon_core::Functions::new(&mut w), hero, false);
        let id = w.add(
            ObjectType::Creature,
            "pool_hurlock0",
            "hurlock",
            area,
            [65505.0, 65505.0, 0.0],
        );
        w.get_mut(id).unwrap().active = false;
        w.ensure_pool_ref(id, "hurlock.utc");
        w.add_pooled_object(area, id);
        (w, area, id)
    }

    fn here(area: u32) -> Location {
        Location {
            area,
            position: [3.0, 4.0, 0.0],
            facing: 90.0,
            orientation: None,
        }
    }

    /// The reset's end (0x006ABA30) is slot 0xB0, `Play(1, 1.0, -1.0, 1)`, whatever the reset did: each run asks the host for the
    /// idle row on the creature (a pooled creature's creation runs the reset twice, in `CCArea::CreateObject` and in the CREATEOBJECT handler).
    #[test]
    fn reset_pooled_creature_plays_the_idle_row_0x006aba30() {
        let (mut w, area, id) = pooled_world();
        let mut f = Functions::new(&mut w);
        assert_eq!(f.create_object(32, "hurlock.utc", here(area), "", true, 0), id);
        assert_eq!(f.world.idle_plays, [id, id]);
    }

    /// The reset puts the creature back at the end of its original team's list (RemoveObjectFromTeam, then AddObjectToTeam,
    /// 0x006AB9F6), and copies the original team to the current unconditionally (0x006AB9FB): an unchanged creature keeps its
    /// team and loses its place to those that joined after it.
    #[test]
    fn reset_pooled_creature_renews_its_place_in_its_team_0x006ab9f6() {
        let (mut w, area, id) = pooled_world();
        let other = w.add(ObjectType::Creature, "other", "other", area, [0.0; 3]);
        for (o, seq) in [(id, 1), (other, 2)] {
            let x = w.get_mut(o).unwrap();
            x.state.insert("team", 2);
            x.state.insert("team_seq", seq);
        }
        let mut f = Functions::new(&mut w);
        assert_eq!(f.create_object(32, "hurlock.utc", here(area), "", true, 0), id);
        let (team, seq) = {
            let x = f.world.get(id).unwrap();
            (x.state["team"], x.state["team_seq"])
        };
        assert_eq!(
            team, 2,
            "0x006AB9FB: the original is the current where none was recorded"
        );
        assert!(
            seq > f.world.get(other).unwrap().state["team_seq"],
            "the end of the list"
        );
    }
}

/// `MovementPath::RandomWaitMs` (0x00A62AE0): its own LCG from 0 (0x00C4C364) over the bounds 200 and 400, so the first wait is
/// `(((0 * 0x343FD + 0x269EC3) >> 16) & 0x7FFF) % 200 + 200`, and it never touches the shared stream `RandomBelow` draws.
#[test]
fn random_wait_ms_0x00a62ae0_has_its_own_stream_and_bounds() {
    let mut r = paragon_core::random::Randoms::default();
    assert_eq!(r.random_wait_ms(), 0x26 + 200);
    let shared = paragon_core::random::Randoms::default().random_below(100);
    assert_eq!(r.random_below(100), shared);
    assert!((0..1000).all(|_| (200..400).contains(&r.random_wait_ms())));
}

/// `CCArea::CreatePoolCreatures` (0x00687570) walks the area's `StringMap` (`stdext::hash_map`, MSVC 8: its constructor 0x00849EA0 starts
/// with one bucket, so a map of fewer than four keys is one bucket kept in key order, 0x004C6E40), not the order the pools were opened
/// in: the creatures of the pools made first get the lower ids.
#[test]
fn create_pool_creatures_walks_the_pools_in_the_string_maps_order() {
    let (mut w, area) = world();
    w.interface.game_mode = paragon_core::GameMode::Loading;
    for name in ["charlie", "alpha", "bravo"] {
        assert!(w.create_pool(area, name, 1));
    }
    Functions::new(&mut w).create_pool_creatures(area);
    let id = |name: &str| w.pool(area, name).unwrap()[0];
    assert!(
        id("alpha") < id("bravo") && id("bravo") < id("charlie"),
        "alpha, bravo, charlie"
    );
}

/// `CCObject::SaveToStruct` (0x00697EE0): a model's orientation (`AnimBase::GetOrientation` 0x00A5CD00, called at 0x00697F57) where the
/// holder answers one, else yaw and elevation of +0x130 with no roll (0x00697F5E..0x00697F81). A placeable with no model keeps no roll.
#[test]
fn a_placeable_without_a_model_is_saved_without_the_files_roll() {
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "bag", "bag", area, [0.0; 3]);
    /// Fixture: a 30 degree roll about the model's forward axis (sin and cos of 15 degrees); the vector is the file's
    /// quaternion's Y axis.
    const ROLL_30_DEGREES: [f32; 4] = [0.0, 0.2588, 0.0, 0.9659];
    let roll = ROLL_30_DEGREES;
    w.get_mut(p).unwrap().load_rotation(roll);
    assert_eq!(
        w.get(p).unwrap().saved_rotation(),
        roll,
        "a model keeps the file's quaternion"
    );
    w.get_mut(p).unwrap().state.insert(paragon_core::NO_MODEL, 1);
    let saved = w.get(p).unwrap().saved_rotation();
    /// Fixture: the largest Y component taken as no roll.
    const NO_ROLL: f32 = 1e-3;
    assert!(saved[1].abs() < NO_ROLL, "no model: no roll, {saved:?}");
}

/// The same map past its first growth (`FUN_004C6A50` 0x004C6A5B: `maxidx <= size / 4`, so the fifth key grows it): `maxidx` 2 with the
/// mask still 1, a key in the bucket of its CRC-32 (over the UTF-16 bytes) low bit, each bucket in key order, the bucket 0 first. The
/// CRC-32 low bits of these names (zlib's, over UTF-16LE) are alpha 1, bravo 1, charlie 0, delta 1, echo 0.
#[test]
fn create_pool_creatures_walks_a_grown_string_map_by_bucket_then_key() {
    let (mut w, area) = world();
    w.interface.game_mode = paragon_core::GameMode::Loading;
    for name in ["delta", "alpha", "echo", "bravo", "charlie"] {
        assert!(w.create_pool(area, name, 1));
    }
    Functions::new(&mut w).create_pool_creatures(area);
    let mut by_id: Vec<(u32, &str)> = ["alpha", "bravo", "charlie", "delta", "echo"]
        .into_iter()
        .map(|n| (w.pool(area, n).unwrap()[0], n))
        .collect();
    by_id.sort();
    let order: Vec<&str> = by_id.into_iter().map(|(_, n)| n).collect();
    assert_eq!(order, ["charlie", "echo", "alpha", "bravo", "delta"]);
}

/// Fixture: the tags of the creatures made besides the world's hero.
const TAGS: [&str; 4] = ["a", "b", "c", "d"];

/// A pass over the world's objects takes them in id order, whatever order they joined in: the world keeps its objects in an
/// ordered map (no sort per pass), because the AIMaster's time slice runs a creature's update every few frames and the passes
/// of each update (the party, the interaction partners) were then dearer than the update's budget (`World_Update` 0x0064B010).
#[test]
fn objects_are_passed_in_ascending_id_order() {
    let mut w = World::default();
    let area = w.get(w.hero()).unwrap().area;
    for tag in TAGS {
        w.add(ObjectType::Creature, tag, tag, area, [0.0; 3]);
    }
    let ids = w.ids();
    assert!(ids.is_sorted());
    assert!(ids.len() > TAGS.len());
}

/// Fixture: when the destroy is due (a world time in seconds).
const DESTROY_DUE: f64 = 30.0;
/// Fixture: how long after the world's time a second destroy is due (seconds).
const DESTROY_DELAY: f64 = 5.0;
/// Fixture: a placeable appearance (any: a destroy is not tied to one).
const APPEARANCE: i32 = 5;

/// `DestroyObject` (0x00696A60) sets the flag (+0x2BD) and queues an event 11 in AIMaster's queue, which an area's unload does not
/// purge (0x00683C80 writes no events); `AIMaster::ProcessEvent` (0x0064A8C0) delivers it by the object's id, so the object rebuilt
/// under that id when the area comes back is destroyed when it falls due, and an event that falls due while no object answers is
/// freed (0x0064A9B5).
#[test]
fn unload_leaves_a_pending_destroy_queued_for_its_id_until_the_object_comes_back_or_it_falls_due() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, APPEARANCE);
    destroy::queue(&mut w, p, DESTROY_DUE);
    assert!(w.get(p).unwrap().destroy_pending);
    w.unload(&[p]);
    assert!(w.get(p).is_none());
    assert_eq!(destroy::due_at(&w, p), Some(DESTROY_DUE), "the event stays queued");
    // The area comes back before it falls due: the object of that id is destroyed when it is due.
    let back = w.add_as(Some(p), ObjectType::Placeable, "p", "", area, [0.0; 3]);
    assert_eq!(back, p);
    w.now = DESTROY_DUE;
    w.destroy_due();
    assert!(w.get(p).is_none(), "destroyed as it falls due");
    assert_eq!(destroy::due_at(&w, p), None, "delivered");
    // Falling due while the object is absent: freed with no effect, and nothing is left for a later object of that id.
    let q = placeable(&mut w, area, APPEARANCE);
    let due = w.now + DESTROY_DELAY;
    destroy::queue(&mut w, q, due);
    w.unload(&[q]);
    w.now += DESTROY_DELAY;
    w.destroy_due();
    assert_eq!(destroy::due_at(&w, q), None);
    let later = w.add_as(Some(q), ObjectType::Placeable, "q", "", area, [0.0; 3]);
    w.destroy_due();
    assert!(w.get(later).is_some());
}

/// A save's event 11 (`CAIEvent::ReadBaseFromSave` 0x0079BF60) is queued as read, whether or not its object is in the world yet,
/// and is what the next save writes (`WriteEventQueue` 0x0064A9D0): the flag is no saved field (`CCObject`'s load 0x00698ED0).
#[test]
fn restored_destroy_event_is_queued_for_its_target_and_leaves_the_flag_clear() {
    let (mut w, area) = world();
    let p = placeable(&mut w, area, APPEARANCE);
    assert!(w.restore_plain_event(destroy::DESTROY_EVENT, p, p, DESTROY_DUE));
    assert_eq!(destroy::due_at(&w, p), Some(DESTROY_DUE));
    assert!(!w.get(p).unwrap().destroy_pending);
    w.now = DESTROY_DUE;
    w.destroy_due();
    assert!(w.get(p).is_none());
}

/// `CAppearance::SetGore` (0x00747C40): a creature's gore is kept within 0 and 1, a NaN taken as 1.0; anything but a creature
/// takes none. The script's `SetCreatureGoreLevel` and a cut's SetGore action and its reset go through it.
#[test]
fn appearance_set_gore_0x00747c40_clamps_a_creatures_gore() {
    /// Fixture: a gore past the top.
    const PAST_THE_TOP: f32 = 2.0;
    let (mut w, area) = world();
    let c = w.add(ObjectType::Creature, "c", "c", area, [0.0; 3]);
    let p = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    w.get_mut(c).unwrap().set_gore(PAST_THE_TOP);
    assert_eq!(w.get(c).unwrap().gore, 1.0);
    w.get_mut(c).unwrap().set_gore(-1.0);
    assert_eq!(w.get(c).unwrap().gore, 0.0);
    w.get_mut(c).unwrap().set_gore(f32::NAN);
    assert_eq!(w.get(c).unwrap().gore, 1.0);
    w.get_mut(p).unwrap().set_gore(1.0);
    assert_eq!(w.get(p).unwrap().gore, 0.0, "a placeable has no appearance to take it");
}

/// `CCCreature::SetLocation` (0x006B6BC0): a creature put into another area whose first-entry flag (+0xC54) is still 0 queues
/// SPAWN (0x006B6C0D) and has the flag set; a second move queues none. The script's SetLocation reaches it (0x0065B45B).
#[test]
fn creature_set_location_0x006b6bc0_spawns_on_the_first_entry() {
    use paragon_core::Value::Object as O;
    use paragon_core::script_commands::{GET_LOCATION, SET_LOCATION};
    /// Fixture: script.ldf's EVENT_TYPE_SPAWN, the type the world queues for the first entry.
    const SPAWN: i32 = 3;
    let (mut w, area) = common::world();
    let elsewhere = w.add(paragon_core::ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    let marker = common::creature(&mut w, area, 0, [0.0; 3]);
    let c = common::creature(&mut w, elsewhere, 0, [1.0, 0.0, 0.0]);
    let here = common::call(&mut w, marker, GET_LOCATION, &[O(marker)]).remove(0);
    assert!(!w.has_queued(SPAWN));
    common::call(&mut w, c, SET_LOCATION, &[O(c), here]);
    assert!(w.has_queued(SPAWN));
    assert_eq!(w.get(c).unwrap().area, area);
}
