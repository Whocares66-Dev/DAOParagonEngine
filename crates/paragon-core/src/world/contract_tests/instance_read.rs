//! An object read from its area instance over its template (`CCObject::ReadFields`): its script, flags, group, AI
//! level, listeners and the instance's own values.

use super::*;
use crate::world::area::InstanceReactions;

/// The template's event script, group and switched-off event, and the instance's.
const TEMPLATE_SCRIPT: &str = "template_core";
const INSTANCE_SCRIPT: &str = "instance_core";
const TEMPLATE_GROUP: i32 = 3;
const INSTANCE_GROUP: u32 = 5;
const TEMPLATE_OFF: i32 = 1010;
const INSTANCE_OFF: i32 = 1011;
/// script.ldf's `EVENT_TYPE_SPAWN`.
const SPAWN: i32 = crate::scripting::events::SPAWN;

/// A row of an instance block read over a template: the block, and what the object then holds.
struct Over {
    name: &'static str,
    block: fn() -> InstanceReactions,
    script: &'static str,
    plot: i32,
    group: i32,
    dialog: &'static str,
}

/// When an object is read from its area instance, the object shall immediately take each object-block field the
/// instance has over its template's and keep the template's for each it lacks. [`CCObject::ReadFields` 0x0069AAD0:
/// 0x0069ADCB, 0x0069ADD4, 0x0069AE13, the conversation lowered at 0x0069B21F]
#[test]
fn an_instances_fields_go_over_the_templates() {
    #[rustfmt::skip]
    let rows = [
        Over { name: "an instance with none", block: instance, script: TEMPLATE_SCRIPT, plot: 1, group: TEMPLATE_GROUP, dialog: "template_dlg" },
        Over {
            name: "an empty event script is no override",
            block: || InstanceReactions { event_script: Some(String::new()), ..instance() },
            script: TEMPLATE_SCRIPT,
            plot: 1,
            group: TEMPLATE_GROUP,
            dialog: "template_dlg",
        },
        Over {
            name: "every field given",
            block: || InstanceReactions {
                event_script: Some(INSTANCE_SCRIPT.into()),
                is_destroyable: Some(false),
                plot: Some(false),
                immortal: Some(1),
                group_id: Some(INSTANCE_GROUP),
                conversation: Some("Instance_DLG".into()),
                ..instance()
            },
            script: INSTANCE_SCRIPT,
            plot: 0,
            group: INSTANCE_GROUP as i32,
            dialog: "instance_dlg",
        },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, "c", Vec3::ZERO);
        from_template(&mut w, c, TEMPLATE_SCRIPT, TEMPLATE_GROUP, TEMPLATE_OFF, "template_dlg");
        let block = (row.block)();
        read_instance(&mut w, c, &block);
        assert_eq!(script_of(&w, c), row.script, "{}", row.name);
        assert_eq!(state_of(&w, c, "protection.plot"), Some(row.plot), "{}", row.name);
        assert_eq!(state_of(&w, c, "allegiance.group"), Some(row.group), "{}", row.name);
        assert_eq!(dialog_of(&w, c), row.dialog, "{}", row.name);
        if block.is_destroyable.is_some() {
            assert!(!destroyable(&w, c), "{}", row.name);
            assert_eq!(state_of(&w, c, "protection.immortal"), Some(1), "{}", row.name);
            assert!(w.get(c).unwrap().dialog.is_set(), "{}", row.name);
        }
    }
}

/// When an object is read from its area instance, the object shall immediately switch off the instance's EnabledEvents
/// beside the template's, whatever class it is (a creature, a waypoint, a store). [`CCObject::ReadFields` 0x0069AAD0:
/// the insert in +0x28C at 0x0069AF5F; `CCWayPoint::Load` 0x007C4520, `Store::ReadFields` 0x007EBDD0 calling it]
#[test]
fn an_instances_enabled_events_are_switched_off_beside_the_templates() {
    for kind in [ObjectType::Creature, ObjectType::Waypoint, ObjectType::Store] {
        let (mut w, area) = world();
        let o = object(&mut w, area, kind, "o", Vec3::ZERO);
        from_template(&mut w, o, TEMPLATE_SCRIPT, TEMPLATE_GROUP, TEMPLATE_OFF, "");
        let block = InstanceReactions {
            event_script: Some(INSTANCE_SCRIPT.into()),
            enabled_events: vec![INSTANCE_OFF, SPAWN],
            ..instance()
        };
        read_instance(&mut w, o, &block);
        assert!(
            [TEMPLATE_OFF, INSTANCE_OFF, SPAWN]
                .iter()
                .all(|&k| switched_off(&w, o, k)),
            "{kind:?}"
        );
        assert_eq!(script_of(&w, o), INSTANCE_SCRIPT, "{kind:?}");
    }
}

/// A row of an AI level read: the level and lock the object holds, the instance's AILevel, and what it then holds.
struct Level {
    name: &'static str,
    held: (i32, bool),
    read: Option<i32>,
    then: (i32, bool),
}

/// When an object is read from its area instance with an AILevel, the object shall immediately store the level as
/// given, unchecked, through a lock, and lock it; with none, its level and lock stay. [`CCObject:: ReadFields`
/// 0x0069AAD0: 0x0069B179, the CALL to `SetAILevel` 0x00699FC0 at 0x0069B18B, the lock 0x0069B18D]
#[test]
fn an_instances_ai_level_is_stored_as_given_and_locked() {
    #[rustfmt::skip]
    let rows = [
        Level { name: "none read", held: (2, false), read: None, then: (2, false) },
        Level { name: "over the one held", held: (2, false), read: Some(3), then: (3, true) },
        Level { name: "past 4", held: (2, false), read: Some(7), then: (7, true) },
        Level { name: "-1", held: (2, false), read: Some(-1), then: (-1, true) },
        Level { name: "through a lock", held: (1, true), read: Some(3), then: (3, true) },
        Level { name: "the same again", held: (2, false), read: Some(2), then: (2, true) },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = object(&mut w, area, ObjectType::Creature, "c", Vec3::ZERO);
        ai_level_held(&mut w, c, row.held.0, row.held.1);
        read_instance(
            &mut w,
            c,
            &InstanceReactions {
                ai_level: row.read,
                ..instance()
            },
        );
        assert_eq!(ai_level(&w, c), row.then, "{}", row.name);
    }
}

/// A row of the reaction override read in turn: the instance's GroupOverridden, GroupForceHsti and LastHostileActor.
struct Override {
    overridden: Option<i32>,
    force_hostile: Option<i32>,
    last_hostile: Option<u32>,
    /// The set and value words then, and the last hostile actor.
    then: ((i32, i32), Option<i32>),
}

/// When an object is read from its area instance, the object shall immediately read GroupOverridden into the override's
/// set word and GroupForceHsti into its value word, each apart and each defaulting to its current value, and
/// LastHostileActor where given. [`CCObject::ReadFields` 0x0069AAD0: 0x0069B0CB, 0x0069B0EB, 0x0069B10E]
#[test]
fn the_reaction_override_pair_reads_each_word_apart() {
    #[rustfmt::skip]
    let reads = [
        Override { overridden: None, force_hostile: None, last_hostile: None, then: ((0, 0), None) },
        Override { overridden: Some(1), force_hostile: Some(1), last_hostile: Some(7), then: ((1, 1), Some(7)) },
        Override { overridden: Some(1), force_hostile: None, last_hostile: None, then: ((1, 1), Some(7)) },
        Override { overridden: None, force_hostile: Some(0), last_hostile: None, then: ((1, 0), Some(7)) },
        Override { overridden: Some(0), force_hostile: None, last_hostile: None, then: ((0, 0), Some(7)) },
        Override { overridden: None, force_hostile: Some(1), last_hostile: None, then: ((0, 1), Some(7)) },
        Override { overridden: Some(2), force_hostile: None, last_hostile: None, then: ((2, 1), Some(7)) },
    ];
    let (mut w, area) = world();
    let c = object(&mut w, area, ObjectType::Creature, "c", Vec3::ZERO);
    for (i, read) in reads.iter().enumerate() {
        let block = InstanceReactions {
            group_overridden: read.overridden,
            group_force_hostile: read.force_hostile,
            last_hostile_actor: read.last_hostile,
            ..instance()
        };
        read_instance(&mut w, c, &block);
        let words = (
            state_of(&w, c, "allegiance.reaction_set"),
            state_of(&w, c, "allegiance.reaction_value"),
        );
        let then = (words, state_of(&w, c, "allegiance.last_hostile_actor"));
        let ((set, value), actor) = read.then;
        assert_eq!(then, ((Some(set), Some(value)), actor), "read {i}");
    }
}

/// CCObject::ReadFields (0x0069AAD0) reads a separate record for each event.
/// EventListener::ReadFromGff3 (0x00706290) preserves the order of its ObjectIds, including zeroes.
#[test]
fn an_instances_listeners_keep_their_order_within_each_event_type() {
    let (mut w, area) = world();
    let c = object(&mut w, area, ObjectType::Creature, "c", Vec3::ZERO);
    let block = InstanceReactions {
        listeners: vec![
            (0, vec![5]),
            (1003, vec![6]),
            (3, vec![]),
            (4, vec![8]),
            (5, vec![12, 11, 13]),
            (6, vec![4, 0, 6]),
        ],
        ..instance()
    };
    read_instance(&mut w, c, &block);
    for (kind, ids) in block.listeners {
        assert_eq!(listeners(&w, c, kind), ids, "event {kind}");
    }
}

/// CCObject::ReadFields (0x0069AAD0) appends a new EventListener even for an existing type.
/// DeliverEventScript (0x006985F0) dispatches to the first match returned by FindEventListener (0x00697350).
#[test]
fn a_repeated_listener_type_dispatches_only_the_first_record() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, "c", Vec3::ZERO);
    w.listen(c, 9, 3);
    read_instance(
        &mut w,
        c,
        &InstanceReactions {
            listeners: vec![(3, vec![10])],
            ..instance()
        },
    );
    assert_eq!(listeners(&w, c, 3), [9]);
}

/// When a creature's instance values are read, the creature shall immediately be given only the fields the instance
/// has, its TeamId as its team (the current and the original alike); a placeable's instance is its class's reader's,
/// and gives no value here. [`CCObject::ReadFields` 0x0069AAD0: TeamId into +0x3C4 and +0x3C8 at 0x0069B154;
/// `CCCreature::ReadFields` 0x006C06F0]
#[test]
fn an_instance_gives_only_the_fields_it_has() {
    use crate::world::area::InstanceValues;
    assert!(instance_values(&InstanceValues::default(), ObjectType::Creature).is_empty());
    let values = InstanceValues {
        rank: Some(3),
        is_selectable: Some(false),
        team: Some(4),
        ..InstanceValues::default()
    };
    let mut fields = instance_values(&values, ObjectType::Creature);
    fields.sort_unstable();
    assert_eq!(
        fields,
        [
            ("allegiance.original_team", 4),
            ("allegiance.team", 4),
            ("creature.profile.rank", 3),
            ("interaction.interactive", 0),
        ]
    );
    assert!(instance_values(&values, ObjectType::Placeable).is_empty());
}
