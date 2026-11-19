//! An object read from its area instance over its template (`CCObject::ReadFields`): its script, flags, group, AI level,
//! listeners and the instance's own values.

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
        assert_eq!(dialog_of(&w, c).as_deref(), Some(row.dialog), "{}", row.name);
        if block.is_destroyable.is_some() {
            assert!(!destroyable(&w, c), "{}", row.name);
            assert_eq!(state_of(&w, c, "protection.immortal"), Some(1), "{}", row.name);
            assert_eq!(state_of(&w, c, "has_conversation"), Some(1), "{}", row.name);
        }
    }
}

/// When an object is read from its area instance, the object shall immediately switch off the instance's EnabledEvents beside
/// the template's, whatever class it is (a creature, a waypoint, a store). [`CCObject::ReadFields` 0x0069AAD0: the insert in
/// +0x28C at 0x0069AF5F; `CCWayPoint::Load` 0x007C4520, `Store::ReadFields` 0x007EBDD0 calling it]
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
    let rows = [
        Level {
            name: "none read",
            held: (2, false),
            read: None,
            then: (2, false),
        },
        Level {
            name: "over the one held",
            held: (2, false),
            read: Some(3),
            then: (3, true),
        },
        Level {
            name: "past 4",
            held: (2, false),
            read: Some(7),
            then: (7, true),
        },
        Level {
            name: "-1",
            held: (2, false),
            read: Some(-1),
            then: (-1, true),
        },
        Level {
            name: "through a lock",
            held: (1, true),
            read: Some(3),
            then: (3, true),
        },
        Level {
            name: "the same again",
            held: (2, false),
            read: Some(2),
            then: (2, true),
        },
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
    /// The override then (none: off) and the last hostile actor.
    then: (Option<i32>, Option<i32>),
}

/// When an object is read from its area instance, the object shall immediately read GroupOverridden and GroupForceHsti
/// each defaulting to its current value, and LastHostileActor where given. [`CCObject:: ReadFields` 0x0069AAD0:
/// 0x0069B0CB, 0x0069B0EB, 0x0069B10E]
#[test]
fn the_reaction_override_pair_defaults_each_to_its_current_value() {
    let reads = [
        Override {
            overridden: None,
            force_hostile: None,
            last_hostile: None,
            then: (None, None),
        },
        Override {
            overridden: Some(1),
            force_hostile: Some(1),
            last_hostile: Some(7),
            then: (Some(1), Some(7)),
        },
        Override {
            overridden: Some(1),
            force_hostile: None,
            last_hostile: None,
            then: (Some(1), Some(7)),
        },
        Override {
            overridden: None,
            force_hostile: Some(0),
            last_hostile: None,
            then: (Some(0), Some(7)),
        },
        Override {
            overridden: None,
            force_hostile: None,
            last_hostile: None,
            then: (Some(0), Some(7)),
        },
        Override {
            overridden: Some(0),
            force_hostile: None,
            last_hostile: None,
            then: (None, Some(7)),
        },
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
        let then = (
            state_of(&w, c, "allegiance.reaction_override"),
            state_of(&w, c, "allegiance.last_hostile_actor"),
        );
        assert_eq!(then, read.then, "read {i}");
    }
}

/// A row of EventListeners records: (EventType, ids) in the file's order, an id 0 standing for an element without ObjectId.
struct Records {
    name: &'static str,
    before: &'static [(i32, u32)],
    records: &'static [(i32, &'static [u32])],
    /// (type, the ids listening under it).
    then: &'static [(i32, &'static [u32])],
}

/// When an object is read from its area instance, the object shall immediately append each EventListeners record's ids,
/// in order, under its EventType (0 if none), after those already listening. [`EventListener::ReadFromGff3` 0x00706290:
/// 0x007062A9, 0x007062D6, 0x007062E8, the loop 0x007062F0-0x0070633B, 0x00706302, `push_back` 0x00706325;
/// `CCObject::ReadFields` 0x0069B0B1]
#[test]
fn an_instances_listeners_are_appended_under_their_event_type() {
    #[rustfmt::skip]
    let rows = [
        Records { name: "by type", before: &[], records: &[(0, &[5]), (1003, &[6])], then: &[(0, &[5]), (1003, &[6])] },
        Records { name: "no list, then one", before: &[], records: &[(3, &[]), (4, &[8])], then: &[(3, &[]), (4, &[8])] },
        Records { name: "the list's order", before: &[], records: &[(3, &[12, 11, 13])], then: &[(3, &[12, 11, 13])] },
        Records { name: "an element without an id is 0 in its place", before: &[], records: &[(3, &[4, 0, 6])], then: &[(3, &[4, 0, 6])] },
        Records { name: "after those already listening", before: &[(3, 9)], records: &[(3, &[10])], then: &[(3, &[9, 10])] },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = object(&mut w, area, ObjectType::Creature, "c", Vec3::ZERO);
        for &(kind, id) in row.before {
            w.listen(c, id, kind);
        }
        let block = InstanceReactions {
            listeners: row.records.iter().map(|&(k, ids)| (k, ids.to_vec())).collect(),
            ..instance()
        };
        read_instance(&mut w, c, &block);
        for &(kind, ids) in row.then {
            assert_eq!(listeners(&w, c, kind), ids, "{}", row.name);
        }
    }
}

/// When a creature's instance values are read, the creature shall immediately be given only the fields the instance has,
/// its TeamId as its team (the current and the original alike); a placeable's instance is its class's reader's, and gives
/// no value here. [`CCObject::ReadFields` 0x0069AAD0: TeamId into +0x3C4 and +0x3C8 at 0x0069B154; `CCCreature::ReadFields`
/// 0x006C06F0]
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
    assert_eq!(
        instance_values(&values, ObjectType::Creature),
        [
            ("interaction.interactive", 0),
            ("allegiance.team", 4),
            ("allegiance.original_team", 4),
            ("creature.profile.rank", 3)
        ]
    );
    assert!(instance_values(&values, ObjectType::Placeable).is_empty());
}
