//! The party's requirements: what it keeps for each pool member and for the pool (the follower record's fields, the
//! item abilities, the names, the run/walk and hold keys, the stored items), and `CCPlayer`'s making and deleting of
//! the party and the hero.

use super::*;
use crate::game::abilities::giving::{ABILITY_ACQUIRED, ACQUIRED, LOST};
use crate::game::items::ItemData;
use crate::game::party::item_abilities::{
    ItemInstance, add_or_update_instance, instance_of, on_item_added, remove_item_ability_from_members,
};
use crate::game::party::player::{
    DEFAULT_PLAYER, create_hero, destroy_party, hero_template, load_from_savegame, raise_entry_events,
};
use crate::game::party::tests_support::party_of_three;
use crate::scripting::commands::names::{GET_FOLLOW_PARTY_LEADER, GET_FOLLOWER_SUB_STATE, IS_FOLLOWER_LOCKED};

// The follower record's fields.

/// The three record fields a script writes and reads: (name, the setter, the getter, the answer with no record).
#[rustfmt::skip]
const FIELDS: [(&str, u16, u16, i32); 3] = [
    ("sub-state", SET_FOLLOWER_SUB_STATE, GET_FOLLOWER_SUB_STATE, 0),
    ("locked", SET_FOLLOWER_LOCKED, IS_FOLLOWER_LOCKED, 0),
    ("follows the leader", SET_FOLLOW_PARTY_LEADER, GET_FOLLOW_PARTY_LEADER, 1),
];

/// What a script reads of a creature's record: (sub-state, locked, follows), one int each.
fn fields(w: &mut World, o: u32) -> [i32; 3] {
    FIELDS.map(|(_, _, get, _)| ask(w, get, o))
}

/// When a script sets a pool member's sub-state, lock or follow byte, the party shall immediately write that field of
/// its record alone; with no record, nothing. [ForScript_SetFollowerSubState 0x00632880, ForScript_SetFollowerLocked
/// 0x00632950, ForScript_SetFollowPartyLeader 0x00632A20, the commands' SETNZ 0x0065EBA4, LoadFromStruct 0x006BEC1B,
/// 0x006BEC55, 0x006BEC89]
#[test]
fn a_record_field_written_by_a_script_changes_that_field_alone() {
    // (field, the int given, what is read back)
    const CASES: [(usize, i32, i32); 13] = [
        (0, 3, 3),
        (0, -7, -7),
        (0, i32::MAX, i32::MAX),
        (0, i32::MIN, i32::MIN),
        (1, 1, 1),
        (1, -1, 1),
        (1, 256, 1),
        (1, i32::MIN, 1),
        (1, 0, 0),
        (2, 0, 0),
        (2, -1, 1),
        (2, i32::MAX, 1),
        (2, 1, 1),
    ];
    for (field, given, read) in CASES {
        let (name, set, _, _) = FIELDS[field];
        for whose in ["a follower", "the hero"] {
            let (mut w, hero) = hero_alone();
            let f = follower(&mut w, "f", ACTIVE);
            let o = if whose == "the hero" { hero } else { f };
            // The other fields away from a new record's, so a write to the wrong one shows.
            let start = [9, 1, 0];
            for (i, (_, s, _, _)) in FIELDS.iter().enumerate() {
                call(&mut w, hero, *s, &[O(o), I(start[i])]);
            }
            let lists = (pool(&w), members(&w), ask(&mut w, GET_FOLLOWER_STATE, o));
            call(&mut w, hero, set, &[O(o), I(given)]);
            let mut expected = start;
            expected[field] = read;
            assert_eq!(fields(&mut w, o), expected, "{name} {given} on {whose}");
            assert_eq!(
                (pool(&w), members(&w), ask(&mut w, GET_FOLLOWER_STATE, o)),
                lists,
                "{name}"
            );
        }
    }
    // No record: nothing is kept, through the command or the backend a load calls, and a later record is a new one.
    let (mut w, hero) = hero_alone();
    let outside = stranger(&mut w, "outside");
    for (_, set, _, _) in FIELDS {
        call(&mut w, hero, set, &[O(outside), I(0)]);
        call(&mut w, hero, set, &[O(outside), I(5)]);
    }
    crate::game::party::follower_info::for_script_set_follower_locked(&mut w, outside, true);
    crate::game::party::follower_info::for_script_set_follower_sub_state(&mut w, outside, 4);
    crate::game::party::follower_info::for_script_set_follow_party_leader(&mut w, outside, false);
    assert_eq!(fields(&mut w, outside), [0, 0, 1], "no record, the defaults");
    assert!(!pool(&w).contains(&outside), "none made");
    set_state(&mut w, outside, AVAILABLE);
    assert_eq!(fields(&mut w, outside), [0, 0, 1], "the new record's");
}

/// When a script asks a creature's sub-state, lock or follow byte, the party shall immediately answer its record's
/// field, or 0, 0 and 1 with no record. [ForScript_GetFollowerSubState 0x006328E0, ForScript_IsFollowerLocked
/// 0x006329B0, ForScript_GetFollowPartyLeader 0x00632A80, AddToPool's record 0x0063A0D5]
#[test]
fn a_record_field_asked_answers_the_record_or_the_default() {
    let (mut w, hero) = hero_alone();
    let new = follower(&mut w, "new", AVAILABLE);
    let gone = follower(&mut w, "gone", ACTIVE);
    for (_, set, _, _) in FIELDS {
        call(&mut w, hero, set, &[O(gone), I(1)]);
    }
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(gone), I(0)]);
    set_state(&mut w, gone, 0);
    let never = stranger(&mut w, "never");
    let thing = w.add(ObjectType::Placeable, "p", "", w.module(), Vec3::ZERO);
    let set = follower(&mut w, "set", ACTIVE);
    call(&mut w, hero, SET_FOLLOWER_SUB_STATE, &[O(set), I(-2)]);
    call(&mut w, hero, SET_FOLLOWER_LOCKED, &[O(set), I(1)]);
    call(&mut w, hero, SET_FOLLOW_PARTY_LEADER, &[O(set), I(0)]);
    // (case, who, what a script reads)
    let cases = [
        ("a new record", new, [0, 0, 1]),
        ("the hero's record", hero, [0, 0, 1]),
        ("a record written", set, [-2, 1, 0]),
        ("gone from the pool", gone, [0, 0, 1]),
        ("never in the pool", never, [0, 0, 1]),
        ("a placeable", thing, [0, 0, 1]),
        ("no object", OBJECT_INVALID, [0, 0, 1]),
    ];
    for (case, o, read) in cases {
        for (name, _, get, _) in FIELDS {
            assert_eq!(
                call(&mut w, hero, get, &[O(o)]).len(),
                1,
                "{case}: {name} pushes one int"
            );
        }
        assert_eq!(fields(&mut w, o), read, "{case}");
        assert_eq!(fields(&mut w, o), read, "{case}: asking again");
    }
    assert!(
        !pool(&w).contains(&never) && !pool(&w).contains(&gone),
        "asking makes no record"
    );
}

// The item abilities.

/// An item ability, and a second one.
const POULTICE: i32 = 200_011;
const OTHER_ABILITY: i32 = 200_012;
/// script.ldf's INVALID_ITEM_ABILITY: an item with no ability.
const NO_ABILITY: i32 = 200_000;

/// An item of `tag` giving `ability`, in no pack.
fn item(w: &mut World, tag: &str, ability: i32) -> u32 {
    let id = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
    let mut data = ItemData::of(&crate::game::items::ItemTemplate::default());
    data.ability = ability;
    data.stack = 1;
    w.insert_part(id, data);
    id
}

/// The hero, an active follower and an available one, in an area.
fn item_party() -> (World, u32, u32, u32) {
    let mut w = World::default();
    crate::test_support::install_item_ability_types(&mut w);
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    let active = w.add(ObjectType::Creature, "active", "active", area, Vec3::ZERO);
    let idle = w.add(ObjectType::Creature, "idle", "idle", area, Vec3::ZERO);
    set_state(&mut w, active, ACTIVE);
    set_state(&mut w, idle, AVAILABLE);
    (w, hero, active, idle)
}

/// The source item of `who`'s instance of an ability for a tag, as the interface reads it.
fn source(w: &World, who: u32, ability: i32, tag: &str) -> Option<u32> {
    instance_of(w, who, ability, tag).map(|i| i.item)
}

/// The ABILITY_ACQUIRED events waiting for `who` whose int 0 is `which` (ACQUIRED or LOST): (objects, ints).
fn told(w: &World, who: u32, which: i32) -> Vec<(Vec<u32>, Vec<i32>)> {
    w.pending_events()
        .into_iter()
        .filter(|(to, q)| *to == who && q.event.kind == ABILITY_ACQUIRED && q.event.data.ints().first() == Some(&which))
        .map(|(_, q)| (q.event.data.objects().to_vec(), q.event.data.ints().to_vec()))
        .collect()
}

/// How many times `who` holds `ability`.
fn held(w: &World, who: u32, ability: i32) -> usize {
    w.abilities(who).unwrap().iter().filter(|&&a| a == ability).count()
}

/// Queues a use of `ability` on `who`.
fn queue_use(w: &mut World, who: u32, ability: i32) {
    let use_it = crate::game::commands::CommandData {
        kind: crate::game::commands::USE_ABILITY,
        ints: vec![ability],
        ..crate::game::commands::CommandData::default()
    };
    assert!(w.add_command(who, use_it));
}

/// The uses of `ability` queued on `who`.
fn uses_queued(w: &World, who: u32, ability: i32) -> usize {
    w.orders(who)
        .unwrap()
        .commands
        .iter()
        .filter(|c| c.kind == crate::game::commands::USE_ABILITY && c.ints.first() == Some(&ability))
        .count()
}

/// When an item with an ability enters the party's pack, the party shall immediately give every pool member the ability
/// and an instance for the item's tag, unless the hero has one. [OnItemAdded 0x006313A0, AddItemAbilityToMembers
/// 0x0062FA70, 0x0062FA8C, 0x0062FACB; CCCreature::AddAbility 0x006A8A70; AddAbility 0x0071EAC0, 0x0071EB34;
/// QueueAbilityAcquiredEvent 0x0071A450]
#[test]
fn an_item_entering_the_pack_gives_its_ability_to_the_pool() {
    let (mut w, hero, active, idle) = item_party();
    let pot = item(&mut w, "pot", POULTICE);
    let before: Vec<i32> = w.abilities(active).unwrap().iter().copied().collect();
    on_item_added(&mut w, pot);
    for who in [hero, active, idle] {
        assert_eq!(source(&w, who, POULTICE, "POT"), Some(pot), "every pool member");
        assert_eq!(told(&w, who, ACQUIRED), [(vec![who, pot], vec![ACQUIRED, POULTICE])]);
    }
    let after: Vec<i32> = w.abilities(active).unwrap().iter().copied().collect();
    assert_eq!(after[..before.len()], before[..], "appended");
    assert_eq!(after[before.len()..], [POULTICE]);

    // (case, the second item's tag and ability, its own instance's source afterwards: the item or none)
    let cases = [
        ("the same tag is no second source", "pot", POULTICE, false),
        ("the same tag in other case", "POT", POULTICE, false),
        ("another tag makes its own instance", "pot2", POULTICE, true),
        ("an item without an ability", "sword", NO_ABILITY, false),
    ];
    for (case, tag, ability, own) in cases {
        let (mut w, hero, active, _) = item_party();
        let pot = item(&mut w, "pot", POULTICE);
        on_item_added(&mut w, pot);
        let second = item(&mut w, tag, ability);
        on_item_added(&mut w, second);
        for who in [hero, active] {
            assert_eq!(
                source(&w, who, POULTICE, "pot"),
                Some(pot),
                "{case}: the first keeps its source"
            );
            assert_eq!(held(&w, who, POULTICE), 1, "{case}: held once");
            assert_eq!(told(&w, who, ACQUIRED).len(), 1, "{case}: told once");
            let instances = w.party_state().item_abilities[&who].len();
            assert_eq!(instances, 1 + usize::from(own), "{case}");
        }
        if own {
            assert_eq!(source(&w, hero, POULTICE, tag), Some(second), "{case}");
        }
    }
    let (mut w, hero, ..) = item_party();
    let sword = item(&mut w, "sword", NO_ABILITY);
    on_item_added(&mut w, sword);
    assert!(
        !w.party_state().item_abilities.contains_key(&hero),
        "no ability, no instance"
    );
}

/// When a creature is given an item ability with an item, the party shall immediately source the instance of that
/// ability and tag from the item, or append one. [AddOrUpdateInstance 0x0062D760: 0x0062D7F1, 0x0062D81D, 0x0062D85D,
/// 0x0062D896; AbilityInstance 0x0075A230]
#[test]
fn an_item_ability_given_updates_the_instance_of_its_tag_or_appends_one() {
    type Row = (i32, &'static str, u32);

    /// Fixture: two item ids.
    const ITEM_A: u32 = 2;
    const ITEM_B: u32 = 3;
    let none = OBJECT_INVALID;
    // (case, the instances before, the ability and item given, the instances after)
    let cases: [(&str, Vec<Row>, i32, Option<(u32, &str)>, Vec<Row>); 7] = [
        (
            "the same tag without case, in place",
            vec![(OTHER_ABILITY, "pot", ITEM_A), (POULTICE, "pot", ITEM_A)],
            POULTICE,
            Some((ITEM_B, "Pot")),
            vec![(OTHER_ABILITY, "pot", ITEM_A), (POULTICE, "Pot", ITEM_B)],
        ),
        (
            "another tag, a second instance",
            vec![(POULTICE, "tag_a", ITEM_A)],
            POULTICE,
            Some((ITEM_B, "TAG_B")),
            vec![(POULTICE, "tag_a", ITEM_A), (POULTICE, "TAG_B", ITEM_B)],
        ),
        (
            "a new ability, appended",
            vec![(OTHER_ABILITY, "other", ITEM_B)],
            POULTICE,
            Some((ITEM_A, "pot")),
            vec![(OTHER_ABILITY, "other", ITEM_B), (POULTICE, "pot", ITEM_A)],
        ),
        (
            "an empty tag takes the first",
            vec![(POULTICE, "tag_a", 1)],
            POULTICE,
            Some((ITEM_A, "")),
            vec![(POULTICE, "", ITEM_A)],
        ),
        ("no item, none held", vec![], POULTICE, None, vec![(POULTICE, "", none)]),
        (
            "no item keeps the first",
            vec![(POULTICE, "tag_a", ITEM_A)],
            POULTICE,
            None,
            vec![(POULTICE, "tag_a", ITEM_A)],
        ),
        (
            "an item of another ability",
            vec![(OTHER_ABILITY, "pot", ITEM_A)],
            POULTICE,
            Some((ITEM_B, "pot")),
            vec![(OTHER_ABILITY, "pot", ITEM_A), (POULTICE, "pot", ITEM_B)],
        ),
    ];
    let rows = |list: &[Row]| -> Vec<ItemInstance> {
        list.iter()
            .map(|&(ability, tag, item)| ItemInstance {
                ability,
                tag: tag.into(),
                item,
            })
            .collect()
    };
    for (case, before, ability, given, after) in cases {
        let (mut w, _) = hero_alone();
        let who = stranger(&mut w, "who");
        w.party_state_mut().item_abilities.insert(who, rows(&before));
        add_or_update_instance(&mut w, who, ability, given);
        assert_eq!(w.party_state().item_abilities[&who], rows(&after), "{case}");
    }
    // The item's own path: a second item of a held tag, given to one creature, moves the source and makes no second.
    let (mut w, _, active, _) = item_party();
    let a = item(&mut w, "pot", POULTICE);
    let b = item(&mut w, "POT", POULTICE);
    add_or_update_instance(&mut w, active, POULTICE, Some((a, "pot")));
    add_or_update_instance(&mut w, active, POULTICE, Some((b, "POT")));
    assert_eq!(w.party_state().item_abilities[&active], rows(&[(POULTICE, "POT", b)]));
}

/// When a creature's instance of an ability is asked for a tag, the party shall immediately answer the first instance
/// of that ability whose tag equals it without case. [AbilityInstance::FindInList 0x0062A300: 0x0062A313, 0x0062A35D,
/// 0x0062A367, 0x0062A37B, 0x0062A39B]
#[test]
fn an_instance_is_found_by_its_ability_and_its_tag_without_case() {
    const ITEM_A: u32 = 2;
    const ITEM_B: u32 = 3;
    let (mut w, _) = hero_alone();
    let who = stranger(&mut w, "who");
    let empty = stranger(&mut w, "empty");
    let list = [
        (OTHER_ABILITY, "pot", 1),
        (POULTICE, "tag_a", ITEM_A),
        (POULTICE, "Tag_B", ITEM_B),
    ];
    w.party_state_mut().item_abilities.insert(
        who,
        list.iter()
            .map(|&(ability, tag, item)| ItemInstance {
                ability,
                tag: tag.into(),
                item,
            })
            .collect(),
    );
    w.party_state_mut().item_abilities.insert(empty, Vec::new());
    // (case, whose, the ability and tag asked, the source found)
    #[rustfmt::skip]
    let cases = [
        ("an empty tag, the first of the ability", who, POULTICE, "", Some(ITEM_A)),
        ("a tag in other case", who, POULTICE, "TAG_B", Some(ITEM_B)),
        ("the first's tag", who, POULTICE, "tag_A", Some(ITEM_A)),
        ("a tag no instance has", who, POULTICE, "tag_c", None),
        ("another ability's tag", who, OTHER_ABILITY, "pot", Some(1)),
        ("an ability with no instance", who, POULTICE + 5, "", None),
        ("an empty list", empty, POULTICE, "", None),
        ("no list", OBJECT_INVALID, POULTICE, "", None),
    ];
    for (case, o, ability, tag, found) in cases {
        assert_eq!(source(&w, o, ability, tag), found, "{case}");
    }
}

/// When an item that sources an ability leaves the pack, the party shall immediately source it from another item of its
/// tag, or take the active members' instance and ability. [OnItemRemoved 0x00631470, RemoveItemAbilityFromMembers
/// 0x0062FB40, 0x0062FC66; FindAbilityItem 0x006A6400; CCCreature::RemoveAbility 0x006A8A40; RemoveAbility 0x0071EF00,
/// 0x0071EF66, 0x0071EF73]
#[test]
fn an_item_leaving_the_pack_passes_its_source_on_or_takes_the_ability() {
    // Another of the tag in the pack: the whole pool shares its replacement.
    let (mut w, hero, active, idle) = item_party();
    let (a, b) = (item(&mut w, "pot", POULTICE), item(&mut w, "pot", POULTICE));
    on_item_added(&mut w, a);
    w.holdings_mut(w.party()).unwrap().inventory.push(b);
    remove_item_ability_from_members(&mut w, a, POULTICE, "pot");
    assert_eq!(
        [hero, active, idle].map(|o| source(&w, o, POULTICE, "pot")),
        [Some(b); 3]
    );
    remove_item_ability_from_members(&mut w, a, POULTICE, "pot");
    assert_eq!(source(&w, hero, POULTICE, "pot"), Some(b), "not the source: nothing");

    // (case, an item of another tag left in the pack: whether the ability is kept)
    for (case, other_tag_left) in [("another tag left", true), ("nothing left", false)] {
        let (mut w, hero, active, idle) = item_party();
        let (pot, elixir) = (item(&mut w, "pot", POULTICE), item(&mut w, "elixir", POULTICE));
        on_item_added(&mut w, pot);
        on_item_added(&mut w, elixir);
        if other_tag_left {
            w.holdings_mut(w.party()).unwrap().inventory.push(elixir);
        }
        for o in [hero, active, idle] {
            queue_use(&mut w, o, POULTICE);
        }
        remove_item_ability_from_members(&mut w, pot, POULTICE, "pot");
        for o in [hero, active] {
            assert_eq!(source(&w, o, POULTICE, "pot"), None, "{case}: the instance goes");
            if other_tag_left {
                assert_eq!(
                    source(&w, o, POULTICE, "elixir"),
                    Some(elixir),
                    "{case}: another tag's stays"
                );
            }
            assert_eq!(uses_queued(&w, o, POULTICE), 0, "{case}: the uses go");
            assert_eq!(held(&w, o, POULTICE), usize::from(other_tag_left), "{case}");
            let lost = if other_tag_left {
                vec![]
            } else {
                vec![(vec![o, OBJECT_INVALID], vec![LOST, POULTICE])]
            };
            assert_eq!(told(&w, o, LOST), lost, "{case}");
        }
        assert_eq!(source(&w, idle, POULTICE, "pot"), Some(OBJECT_INVALID), "{case}");
        assert_eq!(uses_queued(&w, idle, POULTICE), 1, "{case}");
        assert!(told(&w, idle, LOST).is_empty());
    }

    // A member that does not hold the ability: its instance and its uses stay, and it is told nothing.
    let (mut w, hero, active, _) = item_party();
    let pot = item(&mut w, "pot", POULTICE);
    on_item_added(&mut w, pot);
    *w.abilities_mut(active).unwrap() = Default::default();
    queue_use(&mut w, active, POULTICE);
    remove_item_ability_from_members(&mut w, pot, POULTICE, "pot");
    assert_eq!(source(&w, hero, POULTICE, "pot"), None);
    assert_eq!(source(&w, active, POULTICE, "pot"), Some(pot));
    assert_eq!(uses_queued(&w, active, POULTICE), 1);
    assert!(told(&w, active, LOST).is_empty());
}

/// When a creature other than the hero joins the pool, the party shall immediately give it each of the hero's item
/// ability instances that has a source item. [AddToPool 0x0063A020; GuiAbilitiesAddIfNotOwner 0x00719B30, 0x00719B34,
/// 0x00719B3F; AddInstancesToStats 0x0062A8A0]
#[test]
fn a_creature_joining_the_pool_is_given_the_heros_item_abilities() {
    let (mut w, hero, ..) = item_party();
    let pot = item(&mut w, "pot", POULTICE);
    on_item_added(&mut w, pot);
    w.party_state_mut()
        .item_abilities
        .get_mut(&hero)
        .unwrap()
        .push(ItemInstance {
            ability: OTHER_ABILITY,
            tag: String::new(),
            item: OBJECT_INVALID,
        });
    let late = w.add(ObjectType::Creature, "late", "late", w.module(), Vec3::ZERO);
    set_state(&mut w, late, AVAILABLE);
    assert_eq!(source(&w, late, POULTICE, "pot"), Some(pot));
    assert_eq!(held(&w, late, POULTICE), 1);
    assert_eq!(told(&w, late, ACQUIRED), [(vec![late, pot], vec![ACQUIRED, POULTICE])]);
    assert_eq!(held(&w, late, OTHER_ABILITY), 0, "no source item, not given");
    assert_eq!(source(&w, late, OTHER_ABILITY, ""), None);

    // A hero with no instances gives nothing.
    let (mut w, ..) = item_party();
    let late = w.add(ObjectType::Creature, "late", "late", w.module(), Vec3::ZERO);
    let before: Vec<i32> = w.abilities(late).unwrap().iter().copied().collect();
    set_state(&mut w, late, AVAILABLE);
    let after: Vec<i32> = w.abilities(late).unwrap().iter().copied().collect();
    assert_eq!(after, before);
    assert!(told(&w, late, ACQUIRED).is_empty());

    // The hero joining is given nothing from its own instances.
    let (mut w, hero, ..) = item_party();
    let pot = item(&mut w, "pot", POULTICE);
    w.party_state_mut().item_abilities.insert(
        hero,
        vec![ItemInstance {
            ability: POULTICE,
            tag: "pot".into(),
            item: pot,
        }],
    );
    crate::game::party::item_abilities::on_join_pool(&mut w, hero);
    assert_eq!(held(&w, hero, POULTICE), 0);
    assert!(told(&w, hero, ACQUIRED).is_empty());
    assert_eq!(w.party_state().item_abilities[&hero].len(), 1);
}

/// When a creature leaves the pool, the party shall immediately drop its item ability instances, quick bars, auto
/// level-up and heroic stats, and nothing else. [RemoveFromPartyPool 0x0063B8B0, 0x0063B962; UnregisterAttributes
/// 0x00719B70, 0x00719E65, 0x00719E83; DeleteHeroicStatList 0x00796FF0]
#[test]
fn a_creature_leaving_the_pool_loses_its_party_data() {
    use crate::world::properties::BASE;
    use crate::world::properties::set::{HEROIC_FIRST, PARTY_FIRST};
    /// The second heroic property (HeroicStats row 1).
    const HEROIC: i32 = HEROIC_FIRST + 1;
    let (mut w, _, active, idle) = item_party();
    let pot = item(&mut w, "pot", POULTICE);
    on_item_added(&mut w, pot);
    for who in [active, idle] {
        w.interface_mut().quickbars.entry(who).or_default();
        w.interface_mut().auto_level_up.insert(who, 1);
        w.store_property(who, HEROIC, BASE, 7.0);
    }
    w.store_property(active, 1, BASE, 12.0);
    w.store_property(active, PARTY_FIRST + 3, BASE, 5.0);
    set_state(&mut w, active, 0);
    assert_eq!(source(&w, active, POULTICE, "pot"), None);
    assert!(!w.interface().quickbars.contains_key(&active));
    assert!(!w.interface().auto_level_up.contains_key(&active));
    assert!(!crate::gui::quickbar::has_party_data(&w, active));
    let written = w.properties(active).unwrap().written_ids();
    assert!(
        written.iter().all(|p| !(HEROIC_FIRST..PARTY_FIRST).contains(p)),
        "{written:?}"
    );
    assert_eq!(w.property(active, HEROIC, BASE), 0.0);
    assert_eq!(held(&w, active, POULTICE), 1, "its abilities stay");
    assert_eq!(w.property(active, 1, BASE), 12.0);
    assert_eq!(w.property(active, PARTY_FIRST + 3, BASE), 5.0);
    assert_eq!(source(&w, idle, POULTICE, "pot"), Some(pot));
    assert!(w.interface().quickbars.contains_key(&idle) && w.interface().auto_level_up.contains_key(&idle));
    assert_eq!(w.property(idle, HEROIC, BASE), 7.0);
}

// The names, the keys, the stored items.

/// When the party is given its hero, the party shall immediately take the hero's first name, and the hero's surname
/// from background_defaults' `LastName` column (`0x1873D3E9`) for the hero's background index where there is one,
/// leaving the dog's name untouched. [SetHero 0x00630240, 0x00630347; GetFullNameString 0x0062ECC0;
/// GetBackgroundDefaultsIndex 0x0071BE90; GetClass 0x0071B010; GetBackground 0x0071AFB0; GetBase 0x00795A10;
/// 0x0071B059; DAOLib #328]
#[test]
fn the_hero_names_the_party_and_its_background_sets_the_surname() {
    type Stored = &'static [(i32, crate::world::properties::PropertyValue, f32)];

    use crate::game::party::names::set_hero;
    use crate::tables::{background_defaults, column_hash};
    use crate::world::properties::definitions::Row;
    use crate::world::properties::property::Kind;
    use crate::world::properties::{BASE, MODIFIER};
    let table = |row| {
        crate::test_support::Fixture::default()
            .tables(crate::test_support::TableRows::default().int_hashed(
                background_defaults::ID,
                column_hash("LastName") as i32,
                row,
                77,
            ))
            .strings(crate::test_support::Strings::default().string(77, "Cousland"))
    };
    let row = |kind, min| Row {
        kind,
        min,
        max: 10.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    // (case, race, the property rows given, the values stored (property, value kind, value), the row the surname is
    // read from)
    let cases: [(&str, i32, Vec<(i32, Row)>, Stored, i32); 4] = [
        ("stored bases", 2, vec![], &[(27, BASE, 3.0), (37, BASE, 1.0)], 2_301),
        (
            "an unset class its default, a base truncated",
            1,
            vec![(27, row(Kind::Simple, 2.0)), (37, row(Kind::Simple, 0.0))],
            &[(37, BASE, 3.9)],
            1_203,
        ),
        (
            "the base, not the modifier",
            4,
            vec![(27, row(Kind::Attribute, 0.0)), (37, row(Kind::Attribute, 0.0))],
            &[
                (27, BASE, 2.0),
                (27, MODIFIER, 5.0),
                (37, BASE, 1.0),
                (37, MODIFIER, 3.0),
            ],
            4_201,
        ),
        (
            "a class not held is 0",
            3,
            vec![(37, row(Kind::Simple, 0.0))],
            &[(27, BASE, 6.0), (37, BASE, 2.0)],
            3_002,
        ),
    ];
    for (case, race, rows, stored, index) in cases {
        let mut w = World::default();
        let hero = w.hero();
        w.party_state_mut().names.dog = "Barkspawn".into();
        if !rows.is_empty() {
            w.set_property_rows(rows.into_iter().collect());
        }
        {
            let h = w.get_mut(hero).unwrap();
            h.name.text = Some("Aldric".to_string());
            w.creature_data_mut(hero).identity.race = race;
            let p = w.properties_mut(hero).unwrap();
            for &(property, kind, value) in stored {
                p.store(property, kind, value);
            }
        }
        set_hero(&mut w, &table(index), hero);
        assert_eq!(w.party_state().names.last, "Cousland", "{case}: row {index}");
        assert_eq!(w.party_state().names.full(), "Aldric Cousland", "{case}");
        assert_eq!(w.party_state().names.dog, "Barkspawn", "{case}: dog name untouched");
    }
    // A row that names no surname keeps the previous surname.
    let mut w = World::default();
    let hero = w.hero();
    w.party_state_mut().names.last = "Kept".into();
    w.creature_data_mut(hero).identity.race = 3;
    w.properties_mut(hero).unwrap().store(27, BASE, 1.0);
    set_hero(&mut w, &table(2_301), hero);
    assert_eq!(w.party_state().names.last, "Kept");

    // A hero with a talk-table name (`strref`, no literal `text`) and unwritten properties still resolves
    // both its first name (`LocString::GetText` 0x004D1EB0) and its background surname.
    let mut w = World::default();
    let hero = w.hero();
    w.set_property_rows(
        [(27, row(Kind::Simple, 2.0)), (37, row(Kind::Simple, 1.0))]
            .into_iter()
            .collect(),
    );
    assert!(w.properties(hero).unwrap().is_empty());
    w.get_mut(hero).unwrap().name = crate::world::state::object::TlkString {
        strref: Some(50),
        text: None,
    };
    w.creature_data_mut(hero).identity.race = 3;
    let tlk = crate::test_support::Fixture::default()
        .tables(crate::test_support::TableRows::default().int_hashed(
            background_defaults::ID,
            column_hash("LastName") as i32,
            3_201,
            77,
        ))
        .strings(
            crate::test_support::Strings::default()
                .string(50, "Aedan")
                .string(77, "Cousland"),
        );
    set_hero(&mut w, &tlk, hero);
    assert_eq!(w.party_state().names.first, "Aedan");
    assert_eq!(w.party_state().names.last, "Cousland");
}

/// When the party forgets a stored item, the party shall immediately erase its entry, so a save holds it no more.
/// [ForgetStoredItem 0x00636250, WriteToSave 0x006343A0]
#[test]
fn a_forgotten_item_is_no_longer_stored() {
    use crate::game::party::stored_items::{StoredItem, forget_stored_item};
    let (mut w, _, a, _) = party_of_three();
    let stored = StoredItem {
        owner: a,
        slot: 1,
        weapon_set: 0,
    };
    w.party_state_mut().stored_items.insert(5, stored);
    let saved = |w: &World| {
        crate::game::party::membership::write_to_save(w)
            .stored_items
            .into_iter()
            .collect::<Vec<_>>()
    };
    forget_stored_item(&mut w, 9);
    assert_eq!(saved(&w), [(5, stored)], "not stored: nothing");
    forget_stored_item(&mut w, 5);
    assert!(saved(&w).is_empty());
}

// CCPlayer.

/// An area of effect owned by `owner`.
fn aoe_of(w: &mut World, owner: u32) -> u32 {
    let a = w.add(ObjectType::AreaOfEffect, "aoe", "", w.module(), Vec3::ZERO);
    w.aoe_mut(a).unwrap().owner = owner;
    a
}

/// When the party is destroyed, the player shall immediately delete in this order: each pool creature's areas of effect
/// and the creature, then the party object. [DestroyParty 0x0069DDA0: 0x0069DDDC, 0x0069DE55, 0x0069DEAF, 0x0069DEC0,
/// 0x0069DEF3]
#[test]
fn destroying_the_party_deletes_the_pool_then_the_party() {
    use crate::game::party::tests_support::follower as pooled;
    let mut w = World::default();
    let hero = w.hero();
    let party = w.party();
    let members: Vec<u32> = [ACTIVE, AVAILABLE, UNAVAILABLE, SUSPENDED, LOCKED_ACTIVE]
        .into_iter()
        .map(|s| pooled(&mut w, Some(s)))
        .collect();
    let f = members[0];
    let owned = [
        (aoe_of(&mut w, f), f),
        (aoe_of(&mut w, f), f),
        (aoe_of(&mut w, hero), hero),
    ];
    let outside = pooled(&mut w, None);
    let theirs = aoe_of(&mut w, outside);
    let nobodys = aoe_of(&mut w, OBJECT_INVALID);
    w.forget_despawned();
    destroy_party(&mut w);
    let despawned = w.despawned();
    let at = |id: u32| despawned.iter().position(|&d| d == id);
    for m in members.iter().copied().chain([hero]) {
        assert!(w.get(m).is_none() && at(m) < at(party), "{m}: deleted before the party");
    }
    for (a, owner) in owned {
        assert!(
            w.get(a).is_none() && at(a).is_some() && at(a) < at(owner),
            "{a} before its owner"
        );
    }
    assert!(
        w.get(party).is_none() && w.get(w.party()).is_none(),
        "the player names no party"
    );
    assert!(
        [outside, theirs, nobodys].iter().all(|&o| w.get(o).is_some()),
        "outside the pool stays"
    );

    // An id with no creature is passed over.
    let mut w = World::default();
    let hero = w.hero();
    let f = pooled(&mut w, Some(ACTIVE));
    let aoe = aoe_of(&mut w, f);
    w.destroy(hero);
    destroy_party(&mut w);
    assert!(w.get(f).is_none() && w.get(aoe).is_none());

    // No party object: nothing.
    let mut w = World::default();
    let hero = w.hero();
    let f = pooled(&mut w, Some(ACTIVE));
    let aoe = aoe_of(&mut w, f);
    let party = w.party();
    w.destroy(party);
    w.forget_despawned();
    destroy_party(&mut w);
    assert!([hero, f, aoe].iter().all(|&o| w.get(o).is_some()));
    assert!(w.despawned().is_empty());
}

/// script.ldf's EVENT_TYPE_ENTER and EVENT_TYPE_DEATH.
const ENTER: i32 = crate::scripting::event_types::enter::KIND;
const DEATH: i32 = crate::scripting::event_types::death::KIND;

/// The events waiting, as (to, kind, creator, target), front first.
fn waiting(w: &World) -> Vec<(u32, i32, u32, u32)> {
    w.pending_events()
        .iter()
        .map(|(to, q)| (*to, q.event.kind, q.event.creator, q.event.target))
        .collect()
}

/// When a creature's entry events are queued, the player shall name the player's id (0) the ENTER entry's caller and
/// no caller for the DEATH's. [RaiseEntryEvents 0x0069DA70: `[EBP+0x60]` at 0x0069DB00 for 0x0069DB18, -1 for
/// 0x0069DB92; CCPlayer's constructor zeroing +0x60 at 0x0069D66F]
#[test]
fn entry_events_are_queued_by_the_player_and_by_none() {
    let (mut w, hero, a, _) = party_of_three();
    let module = w.module();
    assert!(crate::game::party::selection::set_selection_list(&mut w, &[a], true));
    w.set_dead_for_test(hero, true);
    w.truncate_queue(0);
    raise_entry_events(&mut w, hero);
    let entries: Vec<_> = w.write_event_queue().iter().map(|e| (e.caller, e.target)).collect();
    assert_eq!(
        entries,
        [(crate::game::party::player::PLAYER_ID, module), (OBJECT_INVALID, a)]
    );
}

/// When a creature's entry events are raised, the player shall immediately queue in this order: ENTER (8) to the
/// module, then DEATH (4) for a dead creature, neither naming a target. [RaiseEntryEvents 0x0069DA70: 0x0069DAA7,
/// 0x0069DABD, 0x0069DB18, 0x0069DB2B, 0x0069DB92, no +0x28 written; IsEventEnabled 0x005FFE90; SetEventEnabled
/// 0x00601610; AddEventDeltaTime 0x0064ACE0]
#[test]
fn entry_events_queue_enter_then_a_dead_creatures_death() {
    let none = OBJECT_INVALID;
    // (case, the module's disabled types, the hero dead, the hero's DEATH disabled, the controlled one's DEATH
    // disabled, what waits: 'E' ENTER, 'D' DEATH)
    #[rustfmt::skip]
    let cases: [(&str, &[i32], bool, bool, bool, &str); 7] = [
        ("alive: ENTER", &[], false, false, false, "E"),
        ("dead: ENTER then DEATH", &[], true, false, false, "ED"),
        ("ENTER disabled, alive", &[ENTER], false, false, false, ""),
        ("ENTER disabled, dead", &[ENTER], true, false, false, "D"),
        ("other types disabled", &[DEATH, ENTER + 1, ENTER - 1], false, false, false, "E"),
        ("the creature's DEATH disabled", &[], true, true, false, "E"),
        ("the controlled one's DEATH disabled", &[], true, false, true, "ED"),
    ];
    for (case, disabled, dead, own_death_off, controlled_death_off, expected) in cases {
        let (mut w, hero, a, _) = party_of_three();
        let module = w.module();
        assert!(crate::game::party::selection::set_selection_list(&mut w, &[a], true));
        for &kind in disabled {
            w.set_event_enabled(module, kind, false);
        }
        w.set_dead_for_test(hero, dead);
        if own_death_off {
            w.script_state_mut(hero).unwrap().disabled_events.insert(DEATH);
        }
        if controlled_death_off {
            w.script_state_mut(a).unwrap().disabled_events.insert(DEATH);
        }
        w.truncate_queue(0);
        raise_entry_events(&mut w, hero);
        let want: Vec<_> = expected
            .chars()
            .map(|c| {
                if c == 'E' {
                    (module, ENTER, hero, none)
                } else {
                    (a, DEATH, none, none)
                }
            })
            .collect();
        assert_eq!(waiting(&w), want, "{case}");
    }
    // Disabled then enabled again.
    let (mut w, hero, _, _) = party_of_three();
    let module = w.module();
    w.set_event_enabled(module, ENTER, false);
    w.set_event_enabled(module, ENTER, true);
    w.truncate_queue(0);
    raise_entry_events(&mut w, hero);
    assert_eq!(waiting(&w), [(module, ENTER, hero, OBJECT_INVALID)], "enabled again");

    // No module: nothing.
    let (mut w, hero, _, _) = party_of_three();
    let module = w.module();
    w.destroy(module);
    w.set_dead_for_test(hero, true);
    let before = w.queue_len();
    raise_entry_events(&mut w, hero);
    assert_eq!(w.queue_len(), before);

    // Due now, behind what is due, held while the world is held.
    let (mut w, hero, _, _) = party_of_three();
    let module = w.module();
    w.truncate_queue(0);
    let at = w.world_ms();
    let mut earlier = crate::scripting::events::EventData::new(1);
    earlier.target = module;
    w.queue(crate::scripting::events::Queued {
        at,
        event: earlier,
        script: None,
    });
    w.set_dead_for_test(hero, true);
    w.set_held(true);
    raise_entry_events(&mut w, hero);
    assert!(w.pending_events().iter().all(|(_, q)| q.at == at), "due now");
    assert!(w.next_given_to().is_none(), "held");
    w.set_held(false);
    let order: Vec<i32> = std::iter::from_fn(|| w.next_given_to())
        .map(|(_, q)| q.event.kind)
        .collect();
    assert_eq!(order, [1, ENTER, DEATH]);
}

/// When the hero is made, the player shall immediately make it from its record's template lowered and cut to 32
/// characters, or from `default_player` with no record. [CreateHero 0x0069D910: 0x0069D953, 0x0069D968, 0x0069D97C;
/// CResRef::FromWString 0x00A2A2B0; CopyLowered 0x00A2A090]
#[test]
fn the_hero_is_made_from_its_records_template_or_default_player() {
    // (case, the record's template, the template made from)
    let long = "A".repeat(40);
    let cut = "a".repeat(crate::world::pool::RESREF_LEN);
    let cases = [
        ("no record", None, "default_player"),
        ("lowered", Some("My_Hero"), "my_hero"),
        ("cut to 32", Some(long.as_str()), cut.as_str()),
        ("empty stays empty", Some(""), ""),
    ];
    assert_eq!(DEFAULT_PLAYER, "default_player");
    for (case, record, made) in cases {
        assert_eq!(hero_template(record), made, "{case}");
    }
}

/// If the hero's template fails to load, then the player shall immediately delete the new hero and answer none.
/// [CreateHero 0x0069D910: 0x0069D9E6, 0x0069DA05, 0x0069DA1E, 0x0069DA25, 0x0069DA38, 0x0069DA3E;
/// LoadCreatureFromTemplate 0x0069D8E8; 0x0069E023]
#[test]
fn a_hero_whose_load_fails_is_deleted() {
    let mut w = World::default();
    let old = w.hero();
    let mut seen = None;
    let made = create_hero(&mut w, |w, h| {
        seen = Some((h, w.hero() == h, w.is_hero(h)));
        w.script_state_mut(h).unwrap().script = "laid".into();
        true
    });
    let hero = made.expect("a load that works answers the hero");
    assert_eq!(
        seen,
        Some((hero, true, true)),
        "the hero, rank 1, as its template is laid"
    );
    assert_ne!(hero, old, "a new creature");
    assert_eq!(
        w.get(hero)
            .zip(w.script_state(hero))
            .map(|(c, s)| (c.kind, s.script.as_str())),
        Some((ObjectType::Creature, "laid"))
    );
    assert_eq!(w.hero(), hero);

    let mut w = World::default();
    let mut tried = None;
    assert_eq!(
        create_hero(&mut w, |_, h| {
            tried = Some(h);
            false
        }),
        None
    );
    assert!(w.get(tried.unwrap()).is_none(), "deleted");

    let mut w = World::default();
    w.truncate_queue(0);
    let hero = crate::game_modes::chargen::cc_player::reset_for_char_gen(&mut w, |_, _| false);
    assert!(w.get(hero).is_none());
    assert!(waiting(&w).iter().all(|e| e.1 != ENTER), "no ENTER");

    let mut w = World::default();
    w.truncate_queue(0);
    let saved = crate::game_modes::chargen::cc_player::SavedHero {
        has_hero: true,
        has_party: true,
    };
    let mut party_loaded = false;
    let made = crate::game_modes::chargen::cc_player::create_hero_from_chargen(
        &mut w,
        saved,
        false,
        |_, _| false,
        |_| party_loaded = true,
    );
    assert!(!made && !party_loaded);
    assert!(w.get(w.hero()).is_none());
    assert!(members(&w).iter().all(|&m| w.get(m).is_none()), "no member made");
    let import = crate::game_modes::chargen::cc_player::IMPORT_HERO;
    assert!(waiting(&w).iter().all(|e| e.1 != ENTER && e.1 != import));
}

/// When a game's load reaches the player, the player shall immediately raise the hero's entry events and answer that
/// the load goes on; with no hero, that it fails. [LoadFromSavegame 0x0069DBB0: 0x0069DBD9, 0x0069DD3D, 0x0069DD6F,
/// 0x0069DD72, 0x0069DD89]
#[test]
fn a_load_enters_the_partys_hero() {
    let (mut w, hero, a, _) = party_of_three();
    let module = w.module();
    assert!(crate::game::party::selection::set_selection_list(&mut w, &[a], true));
    w.set_dead_for_test(hero, true);
    w.interface_mut().map_zoom = 0.5;
    w.interface_mut().legend_visible = true;
    w.tick(30.0);
    let played = w.play_time();
    w.truncate_queue(0);
    assert!(load_from_savegame(&mut w));
    assert_eq!(
        waiting(&w),
        [
            (module, ENTER, hero, OBJECT_INVALID),
            (a, DEATH, OBJECT_INVALID, OBJECT_INVALID)
        ]
    );
    assert_eq!(
        (w.interface().map_zoom, w.interface().legend_visible, w.play_time()),
        (0.5, true, played)
    );

    let (mut w, hero, _, _) = party_of_three();
    w.destroy(hero);
    w.truncate_queue(0);
    assert!(!load_from_savegame(&mut w));
    assert!(waiting(&w).is_empty());
}

/// When control passes to a creature in another area, the player shall immediately work out again the AI levels of the
/// area entered and of the area left. [CCPlayer::SetControlled 0x0069D540: 0x0069D554, 0x0069D5C2, 0x0069D5DC;
/// CCArea::SetCurrent 0x006880E0]
#[test]
fn control_passing_to_another_area_wakes_it_and_lets_the_old_one_sleep() {
    use crate::ai::ai_level::{ai_level, update_ai_level};
    use crate::game::party::selection::set_selection;
    let (mut w, here) = crate::test_support::world();
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let away = w.add(ObjectType::Area, "c", "c", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, away);
    let first = crate::test_support::creature(&mut w, here, 0, Vec3::ZERO);
    let near_first = crate::test_support::creature(&mut w, here, 0, Vec3::new(5.0, 0.0, 0.0));
    let second = crate::test_support::creature(&mut w, there, 0, Vec3::ZERO);
    let near_second = crate::test_support::creature(&mut w, there, 0, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(ai_level(&w, near_first), -1);
    set_selection(&mut w, first, false);
    assert!(ai_level(&w, near_first) >= 1, "the area entered wakes");
    assert_eq!(ai_level(&w, near_second), -1);
    set_selection(&mut w, second, false);
    assert_eq!(ai_level(&w, near_first), -1, "the area left sleeps");
    assert!(ai_level(&w, near_second) >= 1);

    let mut w = World::default();
    let hero = w.hero();
    update_ai_level(&mut w, hero);
    let before = ai_level(&w, hero);
    set_selection(&mut w, OBJECT_INVALID, false);
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), hero);
    assert_eq!(ai_level(&w, hero), before);
}

/// When the hold or the run/walk key's message comes, the party shall immediately flip that toggle alone and answer
/// that it took the message. [HandleMessage_ToggleHoldPartyMessage 0x0062F1F0, HandleMessage_ToggleRunWalkMessage
/// 0x0062EC60]
#[test]
fn the_hold_and_run_keys_flip_their_toggle() {
    use crate::game::party::options::{
        handle_message_toggle_hold_party_message, handle_message_toggle_run_walk_message,
    };
    // (case, hold and run before, which key: true the hold's, hold and run after)
    const CASES: [(&str, (bool, bool), bool, (bool, bool)); 4] = [
        ("hold a free party", (false, true), true, (true, true)),
        ("release a held party", (true, false), true, (false, false)),
        ("a running party walks", (false, true), false, (false, false)),
        ("a walking party runs", (true, false), false, (true, true)),
    ];
    for (case, (hold, run), hold_key, after) in CASES {
        let mut party = crate::game::party::PartyData {
            hold,
            run,
            ..Default::default()
        };
        let took = if hold_key {
            handle_message_toggle_hold_party_message(&mut party)
        } else {
            handle_message_toggle_run_walk_message(&mut party)
        };
        assert!(took, "{case}");
        assert_eq!((party.hold, party.run), after, "{case}");
    }
}
