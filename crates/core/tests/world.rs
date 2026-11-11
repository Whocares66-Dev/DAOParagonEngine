//! A placeable's contracts as the pointer meets them (`CCCreature::CanPerformPlaceableAction` 0x006A8860).

mod common;

use paragon_core::{ObjectType, World, can_perform_placeable_action};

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
}

// A creature's controller turned off (`CCCreature::DisableControllerCollision` 0x006A0DF0).
mod controller {
    use super::common::{creature, world};
    use paragon_core::movement::{INTERACTION_COUNT, MANUAL_PLACEMENT, disable_controller_collision, obstacles};
    use paragon_core::{Functions, ObjectType};
    use std::collections::HashMap;

    /// The death clip's event 0x23 (and `Fly`) set the interaction count to 0 (0x0069EBB0: the controller is EXCLUDEd) and the
    /// manual placement flag (0x006A0E02): the creature is no obstacle in another's sweep, and is placed plainly.
    #[test]
    fn disable_controller_collision_excludes_the_controller_and_sets_manual_placement_0x006a0e02() {
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, [0.0; 3]);
        let other = creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
        let blocking = |w: &mut paragon_core::World| {
            let f = Functions::new(w);
            obstacles(&f, walker, &HashMap::new(), [1.0, 0.0]).len()
        };
        super::common::set_health(&mut w, other, 10.0);
        assert_eq!(blocking(&mut w), 1);
        assert!(!w.get(other).unwrap().state.contains_key(MANUAL_PLACEMENT));
        disable_controller_collision(&mut w, other);
        assert_eq!(w.get(other).unwrap().state[INTERACTION_COUNT], 0);
        assert_eq!(w.get(other).unwrap().state[MANUAL_PLACEMENT], 1);
        assert_eq!(blocking(&mut w), 0);
        // A placeable has no controller: nothing is set.
        let door = w.add(ObjectType::Placeable, "d", "d", area, [2.0, 0.0, 0.0]);
        disable_controller_collision(&mut w, door);
        assert!(!w.get(door).unwrap().state.contains_key(MANUAL_PLACEMENT));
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
