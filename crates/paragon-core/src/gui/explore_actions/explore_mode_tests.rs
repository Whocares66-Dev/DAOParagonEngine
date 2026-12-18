// GetObjectCursorName (0x0070CDA0) reads these column hashes from placeable_interactions.
const PLACEABLE_INTERACTIONS: i32 = 100;
const CURSOR_ID_COLUMN: u32 = 0x4f6f_860f;
const DISABLED_CURSOR_ID_COLUMN: u32 = 0xd930_276d;
use crate::math::Vec3;
use crate::test_support::{creature, world};

use crate::game::party::membership::set_follower_state;
use crate::gui::Interface;
use crate::gui::explore_actions::KIND_INVALID;
use crate::gui::explore_actions::creature_cursor_name;
use crate::gui::explore_actions::perform_use_object;

/// GameModeExplore::BeginTargeting 0x0070BA30 (0x0070BA69): with the option byte at ClientOptions +0x614 set the
/// order shows "Target Required" (colour 0xFF1493) and begins no aim; with it clear nothing is shown.
#[test]
fn begin_targeting_0x0070ba30_shows_target_required_and_begins_nothing_with_the_option_set() {
    let mut interface = Interface::default();
    assert!(!interface.refuses_targeting(), "the option off: the aim begins");
    assert!(interface.floaties.is_empty());
    interface.target_required = true;
    assert!(interface.refuses_targeting());
    match interface.floaties.as_slice() {
        [crate::gui::FloatyRequest::Status { text, colour }] => {
            assert_eq!(text, "Target Required");
            assert_eq!(*colour, 0x00ff_1493);
        }
        other => panic!("one status message, got {other:?}"),
    }
}

/// GameModeExplore::GetObjectCursorName 0x0070CDA0 (0x0070CEC0): kind -1 shows "invalid" only for a creature whose
/// in-party byte (+0x4F8) is clear; a member of the party shows "standard".
#[test]
fn get_object_cursor_name_0x0070cda0_shows_invalid_for_kind_minus_one_outside_the_party() {
    let (mut w, area) = world();
    let outsider = creature(&mut w, area, 0, Vec3::ZERO);
    // 0x0070CEB3..0x0070CEDF also covers the default branch.
    for kind in [0, 5, 6, 7] {
        assert_eq!(
            creature_cursor_name(&w, &crate::game::NO_TABLES, outsider, kind),
            "standard"
        );
    }
    let member = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    set_follower_state(&mut w, member, 1);
    assert_eq!(
        creature_cursor_name(&w, &crate::game::NO_TABLES, outsider, KIND_INVALID),
        "invalid"
    );
    assert_eq!(
        creature_cursor_name(&w, &crate::game::NO_TABLES, member, KIND_INVALID),
        "standard"
    );
}

/// A host with tables for the cursor. A placeable's appearance `a0 * 10 + a1` gives a state controller whose every
/// state offers Action0 `a0` and Action1 `a1`. placeable_interactions (100) by column hash: `CursorID` is "open" at
/// row 1, the empty string at row 2, "unlock" at row 3, "destroy" at row 4, "standard" at row 5 and "Standard" at
/// row 6; `Disabledcursorid` is "disabled_unlock" at row 3 and "disabled" at any other. By name its every cell is
/// the column's name, so a label refreshed reads "?Label" or "?DisabledLabel". `talkers` have a conversation.
#[derive(Default)]
struct Cursors {
    talkers: Vec<u32>,
}

impl crate::world::game::Data for Cursors {
    fn m2da_string(&self, table: i32, column: &str, _: i32, _: &str) -> Option<String> {
        (table == PLACEABLE_INTERACTIONS).then(|| column.to_owned())
    }
    fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
        if table != PLACEABLE_INTERACTIONS {
            return None;
        }
        let cell = match (column_hash as u32, row) {
            (CURSOR_ID_COLUMN, 1) => "open",
            (CURSOR_ID_COLUMN, 2) => "",
            (CURSOR_ID_COLUMN, 3) => "unlock",
            (CURSOR_ID_COLUMN, 4) => "destroy",
            (CURSOR_ID_COLUMN, 5) => "standard",
            (CURSOR_ID_COLUMN, 6) => "Standard",
            (DISABLED_CURSOR_ID_COLUMN, 3) => "disabled_unlock",
            (DISABLED_CURSOR_ID_COLUMN, _) => "disabled",
            _ => return None,
        };
        Some(cell.to_owned())
    }
    fn placeable_state(&self, appearance: i32, _: i32) -> Option<[i32; 7]> {
        Some([appearance / 10, 0, 0, appearance % 10, 0, 0, 0])
    }
    fn placeable_state_count(&self, _: i32) -> Option<i32> {
        Some(1)
    }
}

impl crate::gui::explore_actions::ActionHost for Cursors {
    fn data(&self) -> &dyn crate::world::game::Data {
        self
    }
    fn has_conversation(&self, creature: u32) -> bool {
        self.talkers.contains(&creature)
    }
}

/// A world whose hero is alive, selected and so controlled, and its area.
fn controlled_world() -> (crate::world::World, u32) {
    let (mut w, area) = world();
    let hero = w.hero();
    w.set_dead_for_test(hero, false);
    w.party_state_mut().selection.put(&[hero]);
    (w, area)
}

/// A living creature of the hero's group.
fn bystander(w: &mut crate::world::World, area: u32) -> u32 {
    let group = w.standing(w.hero()).unwrap().allegiance.group;
    let c = creature(w, area, group, Vec3::new(2.0, 0.0, 0.0));
    w.set_dead_for_test(c, false);
    c
}

/// A living creature of a group hostile to the hero's, its hostile byte cached.
fn foe(w: &mut crate::world::World, area: u32) -> u32 {
    let group = w.standing(w.hero()).unwrap().allegiance.group;
    let c = creature(w, area, group + 1, Vec3::new(3.0, 0.0, 0.0));
    w.set_dead_for_test(c, false);
    w.set_group_hostility(group, group + 1, 1);
    crate::game::combat::perception::cache_hostility(w, c);
    c
}

/// An interactive placeable offering Action0 `a0` and Action1 `a1` under [`Cursors`].
fn offering(w: &mut crate::world::World, area: u32, a0: i32, a1: i32) -> u32 {
    let p = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "p",
        "p",
        area,
        Vec3::ZERO,
    );
    w.model_state_mut(p).unwrap().appearance = a0 * 10 + a1;
    p
}

/// Both kind functions, named for a failing row.
const KIND_FNS: [(
    &str,
    fn(&crate::world::World, &dyn crate::gui::explore_actions::ActionHost, u32) -> i32,
); 2] = [
    ("primary", crate::gui::explore_actions::get_primary_action_kind),
    ("secondary", crate::gui::explore_actions::get_secondary_action_kind),
];

/// GetPrimaryActionKind (0x0070CAD0) and GetSecondaryActionKind (0x0070CC50) ignore
/// missing objects, other types, and the controlled speaker. Items return 7.
#[test]
fn get_action_kind_ignores_missing_objects_and_the_controlled_creature_but_identifies_items() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let host = Cursors { talkers: vec![hero] };
    let item = w.add(
        crate::world::state::object::ObjectType::Item,
        "i",
        "i",
        area,
        Vec3::ZERO,
    );
    for (which, kind_of) in KIND_FNS {
        for (id, expected) in [
            (crate::scripting::value::OBJECT_INVALID, 0),
            (0x0BAD_0001, 0),
            (area, 0),
            (hero, 0),
            (item, 7),
        ] {
            assert_eq!(kind_of(&w, &host, id), expected, "{which} {id}");
        }
    }
}

/// 0x0070CBAB..0x0070CBC2 (primary), 0x0070CD08..0x0070CD1E (secondary): a living creature whose cached hostile
/// byte is set gives 4, before the conversation test, in any mode.
#[test]
fn get_action_kind_0x0070cad0_0x0070cc50_a_hostile_is_an_attack_before_a_talk() {
    use crate::gui::{GameMode, explore_actions::KIND_ATTACK};
    let (mut w, area) = controlled_world();
    let enemy = foe(&mut w, area);
    let host = Cursors { talkers: vec![enemy] };
    for (which, kind_of) in KIND_FNS {
        assert_eq!(kind_of(&w, &host, enemy), KIND_ATTACK, "{which}");
    }
    w.enter_mode(GameMode::Combat);
    for (which, kind_of) in KIND_FNS {
        assert_eq!(kind_of(&w, &host, enemy), KIND_ATTACK, "{which} in combat");
    }
}

/// 0x0070CBC3..0x0070CBCF (primary), 0x0070CD1F..0x0070CD34 (secondary): a living creature that is not hostile
/// gives 3 where it has a conversation (+0x860) and the game mode is not combat (1): any other mode talks, combat
/// gives 0, and with no conversation it is 0.
#[test]
fn get_action_kind_0x0070cad0_0x0070cc50_a_speaker_is_a_talk_unless_in_combat() {
    use crate::gui::{
        GameMode,
        explore_actions::{KIND_NONE, KIND_TALK},
    };
    let (mut w, area) = controlled_world();
    let speaker = bystander(&mut w, area);
    let host = Cursors { talkers: vec![speaker] };
    for (which, kind_of) in KIND_FNS {
        for mode in [GameMode::Explore, GameMode::Gui, GameMode::Dialog] {
            w.game_mode_controller_mut().set_mode_for_test(mode);
            assert_eq!(kind_of(&w, &host, speaker), KIND_TALK, "{which} {mode:?}");
        }
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Combat);
        assert_eq!(kind_of(&w, &host, speaker), KIND_NONE, "{which} in combat");
        w.game_mode_controller_mut().set_mode_for_test(GameMode::Explore);
        assert_eq!(
            kind_of(&w, &Cursors::default(), speaker),
            KIND_NONE,
            "{which} with no conversation"
        );
    }
}

/// 0x0070CB39..0x0070CB50: a member of the party the controlled creature is not gives 3 while the controlled
/// creature's combat word is 0.
#[test]
fn get_primary_action_kind_0x0070cad0_a_member_is_a_talk_while_out_of_combat() {
    use crate::gui::explore_actions::{KIND_TALK, get_primary_action_kind};
    let (mut w, area) = controlled_world();
    let member = bystander(&mut w, area);
    set_follower_state(&mut w, member, 1);
    assert_eq!(get_primary_action_kind(&w, &Cursors::default(), member), KIND_TALK);
}

/// 0x0070CB43..0x0070CB54: a member gives -1 when the controlled creature's combat word is not 0, or when there is
/// no controlled creature, whether the member is hostile, stealthed or dead: the party test comes first.
#[test]
fn get_primary_action_kind_0x0070cad0_a_member_is_invalid_in_combat_or_with_no_controlled_creature() {
    use crate::gui::explore_actions::{KIND_INVALID, get_primary_action_kind};
    let (mut w, area) = controlled_world();
    let member = foe(&mut w, area);
    set_follower_state(&mut w, member, 1);
    w.creature_data_mut(member).concealment.stealth_mode = 1;
    w.set_dead_for_test(member, true);
    let host = Cursors { talkers: vec![member] };
    let hero = w.hero();
    w.creature_data_mut(hero)
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    assert_eq!(get_primary_action_kind(&w, &host, member), KIND_INVALID);
    w.creature_data_mut(hero)
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::Out);
    w.party_state_mut().selection.put(&[]);
    assert_eq!(get_primary_action_kind(&w, &host, member), KIND_INVALID);
}

/// A dead creature of a group hostile to the hero's, its body bag (a placeable offering Action0 1) and 10 coppers
/// on it.
fn looted_corpse(w: &mut crate::world::World, area: u32) -> u32 {
    let corpse = foe(w, area);
    w.set_dead_for_test(corpse, true);
    let bag = offering(w, area, 1, 0);
    w.creature_data_mut(corpse).corpse.body_bag = Some(bag);
    w.set_money(corpse, 10);
    corpse
}

/// 0x0070CCB8..0x0070CCBE: a member of the party gives -1 (`CMP EAX,0x1 / JNZ / OR EAX,0xffffffff` straight after
/// `CCParty::IsInParty`), out of combat as in it, a talker, hostile or dead; the primary's test of the controlled
/// creature's combat word (0x0070CB47) has no counterpart here.
#[test]
fn get_secondary_action_kind_0x0070cc50_a_member_is_always_invalid() {
    use crate::gui::explore_actions::{KIND_INVALID, get_secondary_action_kind};
    let (mut w, area) = controlled_world();
    let member = bystander(&mut w, area);
    set_follower_state(&mut w, member, 1);
    let host = Cursors { talkers: vec![member] };
    assert_eq!(get_secondary_action_kind(&w, &host, member), KIND_INVALID);
    let hero = w.hero();
    w.creature_data_mut(hero)
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    assert_eq!(get_secondary_action_kind(&w, &host, member), KIND_INVALID);
    let fighter = foe(&mut w, area);
    set_follower_state(&mut w, fighter, 1);
    w.set_dead_for_test(fighter, true);
    w.creature_data_mut(fighter).corpse.body_bag = Some(member);
    assert_eq!(get_secondary_action_kind(&w, &host, fighter), KIND_INVALID);
}

/// 0x0070CCC3..0x0070CD08: after the party test the code goes from the game mode straight to slot 0x1D0, +0x790,
/// +0x4E8 and +0x860 (where the primary's `CMP [ESI+0x7f0],0` at 0x0070CB79 stands): a stealthed hostile gives 4, a
/// stealthed speaker 3 and a stealthed corpse with a bag 8, where the primary gives 0 for each.
#[test]
fn get_secondary_action_kind_0x0070cc50_stealth_is_not_tested() {
    use crate::gui::explore_actions::{
        KIND_ATTACK, KIND_NONE, KIND_TALK, KIND_USE, get_primary_action_kind, get_secondary_action_kind,
    };
    let (mut w, area) = controlled_world();
    let enemy = foe(&mut w, area);
    let speaker = bystander(&mut w, area);
    let corpse = looted_corpse(&mut w, area);
    let host = Cursors { talkers: vec![speaker] };
    for (c, kind) in [(enemy, KIND_ATTACK), (speaker, KIND_TALK), (corpse, KIND_USE)] {
        w.creature_data_mut(c).concealment.stealth_mode = 1;
        assert_eq!(get_secondary_action_kind(&w, &host, c), kind, "{c}");
        assert_eq!(get_primary_action_kind(&w, &host, c), KIND_NONE, "{c}");
    }
}

/// 0x0070CB94 checks HasLootableBodyBag. At 0x0070CCF5 the secondary checks only the link.
/// Both checks precede hostility and conversation.
#[test]
fn corpse_actions_depend_on_loot_for_primary_and_on_the_link_for_secondary() {
    use crate::gui::explore_actions::{get_primary_action_kind, get_secondary_action_kind};
    let (mut w, area) = controlled_world();
    let corpse = looted_corpse(&mut w, area);
    let bag = w.creature_data(corpse).corpse.body_bag;
    let host = Cursors { talkers: vec![corpse] };
    for (money, link, primary, secondary) in [
        (10, bag, 8, 8),
        (0, bag, 0, 8),
        (0, Some(0x0BAD_0002), 0, 8),
        (0, None, 0, 0),
        (10, None, 0, 0),
    ] {
        w.set_money(corpse, money);
        w.creature_data_mut(corpse).corpse.body_bag = link;
        assert_eq!(get_primary_action_kind(&w, &host, corpse), primary, "{money} {link:?}");
        assert_eq!(
            get_secondary_action_kind(&w, &host, corpse),
            secondary,
            "{money} {link:?}"
        );
    }
}

/// 0x0070CBF2 takes either slot for primary use. 0x0070CD4A uses only Action1 for secondary,
/// treating Destroy as an attack. Neither accepts a noninteractive placeable.
#[test]
fn placeable_actions_depend_on_the_slots_and_interactivity() {
    use crate::gui::explore_actions::{get_primary_action_kind, get_secondary_action_kind};
    let (mut w, area) = controlled_world();
    let host = Cursors::default();
    for (a0, a1, interactive, primary, secondary) in [
        (1, 0, true, 8, 0),
        (0, 1, true, 8, 8),
        (3, 4, true, 8, 4),
        (0, 0, true, 0, 0),
        (0, 4, true, 8, 4),
        (1, 4, true, 8, 4),
        (0, 3, true, 8, 8),
        (4, 5, true, 8, 8),
        (1, 1, false, 0, 0),
        (1, 4, false, 0, 0),
    ] {
        let p = offering(&mut w, area, a0, a1);
        w.standing_mut(p).unwrap().interaction.interactive = interactive;
        assert_eq!(
            get_primary_action_kind(&w, &host, p),
            primary,
            "{a0} {a1} {interactive}"
        );
        assert_eq!(
            get_secondary_action_kind(&w, &host, p),
            secondary,
            "{a0} {a1} {interactive}"
        );
    }
}

/// A command of `kind` on `target` (its object 0).
fn on(kind: i32, target: u32) -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind,
        objects: vec![target],
        ..crate::game::commands::CommandData::default()
    }
}

/// GameModeExplore::GetHostileTargetOfCreature 0x0070F2F0 (0x0070F306..0x0070F314): a dead creature has none,
/// though its queue and the command under way attack a hostile one.
#[test]
fn get_hostile_target_of_creature_0x0070f2f0_a_dead_creature_has_none() {
    use crate::{game::commands::ATTACK, gui::explore_actions::hostile_target_of_creature};
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let enemy = foe(&mut w, area);
    w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, enemy));
    w.orders_mut(hero).unwrap().current = Some(on(ATTACK, enemy));
    assert_eq!(hostile_target_of_creature(&w, hero), Some(enemy));
    w.set_dead_for_test(hero, true);
    assert_eq!(hostile_target_of_creature(&w, hero), None);
}

/// 0x0070F338..0x0070F397: the queue is searched from its back (`ECStack::Top`, then `GetPrev`): of two matching
/// commands the one at the back is the answer.
#[test]
fn get_hostile_target_of_creature_0x0070f2f0_the_queue_is_searched_from_the_back() {
    use crate::{
        game::commands::{ATTACK, USE_ABILITY},
        gui::explore_actions::hostile_target_of_creature,
    };
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let first = foe(&mut w, area);
    let second = foe(&mut w, area);
    w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, first));
    w.orders_mut(hero).unwrap().commands.push_back(on(USE_ABILITY, second));
    assert_eq!(hostile_target_of_creature(&w, hero), Some(second));
    // One that does not match at the back is passed over to the next toward the front.
    w.orders_mut(hero)
        .unwrap()
        .commands
        .push_back(on(crate::game::commands::MOVE_TO_OBJECT, second));
    assert_eq!(hostile_target_of_creature(&w, hero), Some(second));
    w.orders_mut(hero).unwrap().commands.push_front(on(ATTACK, second));
    w.orders_mut(hero).unwrap().commands.remove(2);
    assert_eq!(hostile_target_of_creature(&w, hero), Some(first));
}

/// 0x0070F34A..0x0070F382: only ATTACK (1) and USE_ABILITY (25) count, and only on a creature whose hostile byte is
/// set: a move to a hostile one, an attack on a friend, on a placeable flagged hostile, on an id with no object,
/// and a command with no object are all passed over.
#[test]
fn get_hostile_target_of_creature_0x0070f2f0_only_an_attack_or_ability_on_a_hostile_creature_counts() {
    use crate::{
        game::commands::{ATTACK, USE_ABILITY},
        gui::explore_actions::hostile_target_of_creature,
    };
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let enemy = foe(&mut w, area);
    let friend = bystander(&mut w, area);
    let chest = offering(&mut w, area, 1, 0);
    for command in [
        on(crate::game::commands::MOVE_TO_OBJECT, enemy),
        on(crate::game::commands::START_CONVERSATION, enemy),
        on(ATTACK, friend),
        on(USE_ABILITY, friend),
        on(ATTACK, chest),
        on(ATTACK, 0x0BAD_0001),
        crate::game::commands::CommandData {
            kind: ATTACK,
            ..crate::game::commands::CommandData::default()
        },
    ] {
        w.orders_mut(hero).unwrap().commands.push_back(command.clone());
        assert_eq!(hostile_target_of_creature(&w, hero), None, "{command:?}");
    }
    for kind in [ATTACK, USE_ABILITY] {
        w.orders_mut(hero).unwrap().commands.push_back(on(kind, enemy));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(enemy), "{kind}");
        w.orders_mut(hero).unwrap().commands.pop_back();
    }
}

/// 0x0070F375, 0x0070F3D8: the target's test is `GetCreatureById` then the cached hostile byte (+0x4E8) as stored,
/// the groups' hostility now aside, and nothing else of the target: a dead hostile target is still the answer.
#[test]
fn get_hostile_target_of_creature_0x0070f2f0_reads_the_cached_byte_and_not_the_targets_life() {
    use crate::{game::commands::ATTACK, gui::explore_actions::hostile_target_of_creature};
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let enemy = foe(&mut w, area);
    let group = w.standing(hero).unwrap().allegiance.group;
    w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, enemy));
    // Restore the table without a live refresh to distinguish the cache from the current relation.
    w.restore_hostility(&[]);
    assert!(!w.hostile(group, group + 1));
    assert!(w.creature_data(enemy).hostility.is_hostile);
    assert_eq!(
        hostile_target_of_creature(&w, hero),
        Some(enemy),
        "the byte still says hostile"
    );
    w.set_dead_for_test(enemy, true);
    assert_eq!(
        hostile_target_of_creature(&w, hero),
        Some(enemy),
        "dead, still the target"
    );
    w.creature_data_mut(enemy).hostility.is_hostile = false;
    assert_eq!(hostile_target_of_creature(&w, hero), None);
}

/// 0x0070F3A2..0x0070F3E7: with no queued command matching, the command under way is tested the same way; a queued
/// match wins over it.
#[test]
fn get_hostile_target_of_creature_0x0070f2f0_the_command_under_way_comes_after_the_queue() {
    use crate::{
        game::commands::{ATTACK, USE_ABILITY},
        gui::explore_actions::hostile_target_of_creature,
    };
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let queued = foe(&mut w, area);
    let current = foe(&mut w, area);
    let friend = bystander(&mut w, area);
    w.orders_mut(hero).unwrap().current = Some(on(USE_ABILITY, current));
    assert_eq!(hostile_target_of_creature(&w, hero), Some(current));
    w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, friend));
    assert_eq!(hostile_target_of_creature(&w, hero), Some(current));
    w.orders_mut(hero).unwrap().commands.push_front(on(ATTACK, queued));
    assert_eq!(hostile_target_of_creature(&w, hero), Some(queued));
    // The command under way passes the same test: on a friend it is not the answer.
    w.orders_mut(hero).unwrap().commands.clear();
    w.orders_mut(hero).unwrap().current = Some(on(ATTACK, friend));
    assert_eq!(hostile_target_of_creature(&w, hero), None);
}

/// 0x0070F303, 0x0070F3EB: with no command at all, or none matching, the answer is none.
#[test]
fn get_hostile_target_of_creature_0x0070f2f0_nothing_matching_is_none() {
    use crate::{game::commands::ATTACK, gui::explore_actions::hostile_target_of_creature};
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    assert_eq!(hostile_target_of_creature(&w, hero), None);
    let friend = bystander(&mut w, area);
    w.orders_mut(hero).unwrap().commands.push_back(on(ATTACK, friend));
    w.orders_mut(hero).unwrap().current = Some(on(ATTACK, friend));
    assert_eq!(hostile_target_of_creature(&w, hero), None);
}

/// GameModeExplore::GetHostileTargetOfCreatureId 0x00710B60 (0x00710B75 → 0x00710B83): an id that finds no
/// creature, -1 or one with no object, gives none.
#[test]
fn get_hostile_target_of_creature_id_0x00710b60_no_creature_is_none() {
    use crate::{gui::explore_actions::hostile_target_of_creature, scripting::value::OBJECT_INVALID};
    let (w, _) = controlled_world();
    assert_eq!(hostile_target_of_creature(&w, OBJECT_INVALID), None);
    assert_eq!(hostile_target_of_creature(&w, 0x0BAD_0001), None);
}

/// 0x00710B7A: an id that finds a creature gives `GetHostileTargetOfCreature`'s answer for that creature's own
/// commands: of two creatures, only the one attacking a hostile has a target, and a dead one has none.
#[test]
fn get_hostile_target_of_creature_id_0x00710b60_answers_for_the_creature_the_id_names() {
    use crate::{game::commands::ATTACK, gui::explore_actions::hostile_target_of_creature};
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let enemy = foe(&mut w, area);
    let other = bystander(&mut w, area);
    w.orders_mut(other).unwrap().commands.push_back(on(ATTACK, enemy));
    assert_eq!(hostile_target_of_creature(&w, other), Some(enemy));
    assert_eq!(hostile_target_of_creature(&w, hero), None);
    w.set_dead_for_test(other, true);
    assert_eq!(hostile_target_of_creature(&w, other), None);
}

/// The placeable's first action label, none where `RefreshActionLabels` never wrote it.
fn label(w: &crate::world::World, p: u32) -> Option<String> {
    w.placeable(p).and_then(|h| h.labels.primary_action.text.clone())
}

/// 0x0070CDD2, 0x0070CDE0, 0x0070CEEB: an object that is neither a creature (6) nor a placeable (10) is "standard",
/// and "standard" takes no "_pressed".
#[test]
fn get_object_cursor_name_0x0070cda0_another_object_is_standard() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    for (secondary, act) in [(false, false), (true, false), (false, true), (true, true)] {
        let name = get_object_cursor_name(&mut w, &Cursors::default(), area, secondary, act);
        assert_eq!(name, "standard");
    }
}

/// 0x0070CDF6-0x0070CE16: the kind is the secondary's (0x0070CC50) with input 0x32 down, else the primary's
/// (0x0070CAD0): a member of the party the controlled creature is not is "converse" (the primary's talk, 3) and,
/// with the input down, "standard" (the secondary's -1 on a creature in the party).
#[test]
fn get_object_cursor_name_0x0070cda0_a_creature_takes_the_secondary_kind_with_the_input_down() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let member = bystander(&mut w, area);
    set_follower_state(&mut w, member, 1);
    let host = Cursors::default();
    assert_eq!(get_object_cursor_name(&mut w, &host, member, false, false), "converse");
    assert_eq!(get_object_cursor_name(&mut w, &host, member, true, false), "standard");
}

/// 0x0070CE20-0x0070CE65 through the click: a hostile creature (kind 4) is "attack", and "standard" once a selected
/// creature's effects set bit 4 of the party's common flags.
#[test]
fn get_object_cursor_name_0x0070cda0_a_hostile_is_attack_until_combat_is_disabled() {
    use crate::{
        game::effects::{EffectData, FLAG_DISABLE_COMBAT},
        gui::explore_actions::get_object_cursor_name,
    };
    let (mut w, area) = controlled_world();
    let enemy = foe(&mut w, area);
    let host = Cursors::default();
    assert_eq!(get_object_cursor_name(&mut w, &host, enemy, false, false), "attack");
    let hero = w.hero();
    *w.effects_mut(hero).unwrap() = vec![EffectData {
        id: 1,
        kind: 1014,
        duration_type: 3,
        creator: hero,
        flags: FLAG_DISABLE_COMBAT,
        ..EffectData::default()
    }]
    .into();
    assert_eq!(get_object_cursor_name(&mut w, &host, enemy, false, false), "standard");
    assert_eq!(get_object_cursor_name(&mut w, &host, enemy, false, true), "standard");
    w.effects_mut(hero).unwrap().clear();
    w.party_state_mut().selection.put(&[]);
    assert_eq!(
        get_object_cursor_name(&mut w, &host, enemy, false, false),
        "standard",
        "empty selection"
    );
}

/// 0x0070CE6F-0x0070CE93 through the click: a creature with a conversation (kind 3) is "converse", "examine" with
/// its statue byte (+0xC94) set.
#[test]
fn get_object_cursor_name_0x0070cda0_a_speaker_is_converse_and_a_statue_examine() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let speaker = bystander(&mut w, area);
    let host = Cursors { talkers: vec![speaker] };
    assert_eq!(get_object_cursor_name(&mut w, &host, speaker, false, false), "converse");
    w.creature_data_mut(speaker).statue.is_statue = true;
    assert_eq!(get_object_cursor_name(&mut w, &host, speaker, false, false), "examine");
}

/// 0x0070CE9D-0x0070CEA9 through the click: a corpse with a body bag, whose secondary kind is 8, is "chest".
#[test]
fn get_object_cursor_name_0x0070cda0_a_corpse_with_a_bag_is_chest() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let corpse = bystander(&mut w, area);
    let bag = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "bag",
        "bag",
        area,
        Vec3::ZERO,
    );
    w.creature_data_mut(corpse).corpse.body_bag = Some(bag);
    w.set_dead_for_test(corpse, true);
    let name = get_object_cursor_name(&mut w, &Cursors::default(), corpse, true, false);
    assert_eq!(name, "chest");
}

/// 0x0070CED3 back to 0x0070CEC2 through the click: a creature with nothing to do (kind 0) is "standard".
#[test]
fn get_object_cursor_name_0x0070cda0_a_creature_with_no_action_is_standard() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let idle = bystander(&mut w, area);
    let host = Cursors::default();
    for secondary in [false, true] {
        assert_eq!(get_object_cursor_name(&mut w, &host, idle, secondary, true), "standard");
    }
}

/// 0x0070CEFC-0x0070CF03: a placeable whose interactive byte (+0x42C) is clear is "standard": no cell is read and
/// the controlled creature is not asked, so no label is written.
#[test]
fn get_object_cursor_name_0x0070cda0_a_placeable_not_interactive_is_standard_and_asks_nothing() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let p = offering(&mut w, area, 1, 1);
    w.standing_mut(p).unwrap().interaction.interactive = false;
    let host = Cursors::default();
    for secondary in [false, true] {
        assert_eq!(get_object_cursor_name(&mut w, &host, p, secondary, true), "standard");
    }
    assert_eq!(label(&w, p), None);
}

/// 0x0070CF7D-0x0070CFAE: with input 0x32 down the cell is `CursorID`'s at GetAction(1), and the controlled
/// creature is not asked: an Unlock it cannot do still reads `CursorID`, and no label is written.
#[test]
fn get_object_cursor_name_0x0070cda0_a_placeable_with_the_input_down_reads_action1_unasked() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let host = Cursors::default();
    let chest = offering(&mut w, area, 1, 4);
    assert_eq!(get_object_cursor_name(&mut w, &host, chest, true, false), "destroy");
    let locked = offering(&mut w, area, 1, 3);
    assert_eq!(get_object_cursor_name(&mut w, &host, locked, true, false), "unlock");
    assert_eq!(label(&w, chest), None);
    assert_eq!(label(&w, locked), None);
}

/// 0x0070CF37-0x0070CF71: with input 0x32 up the cell is at GetAction(0), `CursorID`'s where the controlled
/// creature's `CanPerformPlaceableAction` (0x006A8860) answers true, as it does for any action but Unlock;
/// 0x0070CF5C-0x0070CF7B: where it answers false (an Unlock by a creature with neither the skill nor the key) the
/// cell is `Disabledcursorid`'s.
#[test]
fn get_object_cursor_name_0x0070cda0_a_placeable_reads_action0s_cursor_by_what_the_creature_can() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    for (case, a0, a1, cursor) in [("can", 1, 4, "open"), ("cannot unlock", 3, 1, "disabled_unlock")] {
        let p = offering(&mut w, area, a0, a1);
        let name = get_object_cursor_name(&mut w, &Cursors::default(), p, false, false);
        assert_eq!(name, cursor, "{case}");
    }
}

/// 0x0070CF4F-0x0070CF57: with input 0x32 up `CanPerformPlaceableAction` runs, and it ends in `RefreshActionLabels`
/// with its answer (0x006A88E2): the first label takes the enabled columns where the creature can and the disabled
/// where not.
#[test]
fn get_object_cursor_name_0x0070cda0_asking_the_creature_refreshes_the_placeables_labels() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let host = Cursors::default();
    let chest = offering(&mut w, area, 1, 0);
    get_object_cursor_name(&mut w, &host, chest, false, false);
    assert_eq!(label(&w, chest).as_deref(), Some("?Label"));
    let locked = offering(&mut w, area, 3, 0);
    get_object_cursor_name(&mut w, &host, locked, false, false);
    assert_eq!(label(&w, locked).as_deref(), Some("?DisabledLabel"));
}

/// 0x0070CFAE then 0x0070CFB7: a cell that is the empty string makes the name empty, which is not "standard" and so
/// takes "_pressed" with the act button down.
#[test]
fn get_object_cursor_name_0x0070cda0_an_empty_cell_is_the_empty_name() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let p = offering(&mut w, area, 2, 0);
    let host = Cursors::default();
    assert_eq!(get_object_cursor_name(&mut w, &host, p, false, false), "");
    assert_eq!(get_object_cursor_name(&mut w, &host, p, false, true), "_pressed");
}

/// 0x0070CFB0-0x0070CFF9: a name other than "standard" exactly takes "_pressed" while input 0x49 is down and is
/// left while it is up: a creature's name, a placeable's cell, and a cell differing from "standard" only in case.
/// 0x0070CFB7-0x0070CFBE: "standard" never takes "_pressed", a table's cell that reads "standard" among them.
#[test]
fn get_object_cursor_name_0x0070cda0_puts_pressed_on_a_name_while_the_act_button_is_down() {
    use crate::gui::explore_actions::get_object_cursor_name;
    let (mut w, area) = controlled_world();
    let host = Cursors::default();
    let enemy = foe(&mut w, area);
    assert_eq!(get_object_cursor_name(&mut w, &host, enemy, false, false), "attack");
    assert_eq!(
        get_object_cursor_name(&mut w, &host, enemy, false, true),
        "attack_pressed"
    );
    let chest = offering(&mut w, area, 1, 6);
    assert_eq!(get_object_cursor_name(&mut w, &host, chest, false, false), "open");
    assert_eq!(
        get_object_cursor_name(&mut w, &host, chest, false, true),
        "open_pressed"
    );
    assert_eq!(
        get_object_cursor_name(&mut w, &host, chest, true, true),
        "Standard_pressed"
    );
    let standard = offering(&mut w, area, 5, 0);
    assert_eq!(get_object_cursor_name(&mut w, &host, standard, false, true), "standard");
    let idle = bystander(&mut w, area);
    assert_eq!(get_object_cursor_name(&mut w, &host, idle, false, true), "standard");
}

/// A creature and a placeable of the same area, the user and the object of a use.
fn user_and_chest() -> (crate::world::World, u32, u32) {
    let (mut w, area) = world();
    let user = creature(&mut w, area, 0, Vec3::ZERO);
    let chest = w.add(
        crate::world::state::object::ObjectType::Placeable,
        "chest",
        "chest",
        area,
        Vec3::ZERO,
    );
    (w, user, chest)
}

/// The last command queued for `user`, which a test expects.
fn last_queued(w: &crate::world::World, user: u32) -> crate::game::commands::CommandData {
    w.orders(user)
        .unwrap()
        .commands
        .back()
        .cloned()
        .expect("a command queued")
}

/// `GameModeExplore::HandleMessage_PerformUseObjectMessage` 0x0070BC60 (0x0070BC83): `Orders::UseObject` is called
/// with the message's object whatever it is (only -1 is skipped, 0x007F6578): a creature's use of an id that is not
/// in the world is queued as the player's use command, where the app once dropped it before the call.
#[test]
fn perform_use_object_0x0070bc60_forwards_an_object_that_is_not_in_the_world() {
    let (mut w, area) = world();
    let user = creature(&mut w, area, 0, Vec3::ZERO);
    perform_use_object(
        &mut crate::scripting::delivery::functions(&mut w).game,
        user,
        0x0BAD_0001,
        2,
    );
    let queued = last_queued(&w, user);
    assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
    assert_eq!(queued.objects, [0x0BAD_0001]);
    // -1 alone is skipped (0x007F6578).
    let before = w.orders(user).unwrap().commands.len();
    perform_use_object(
        &mut crate::scripting::delivery::functions(&mut w).game,
        user,
        u32::MAX,
        2,
    );
    assert_eq!(w.orders(user).unwrap().commands.len(), before);
}

/// 0x0070BC6B..0x0070BC83 orders the message's user to use its object. MOVZX at
/// 0x0070BC64 forwards only the low word of the action.
#[test]
fn perform_use_object_0x0070bc60_orders_the_user_on_the_object_with_the_low_word() {
    for action in [2, 0x0001_0002] {
        let (mut w, user, chest) = user_and_chest();
        perform_use_object(
            &mut crate::scripting::delivery::functions(&mut w).game,
            user,
            chest,
            action,
        );
        let queued = last_queued(&w, user);
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT);
        assert_eq!(queued.objects, [chest]);
        assert_eq!(queued.ints, [2]);
        assert!(w.orders(chest).unwrap().commands.is_empty());
    }
}

/// 0x0070BC6B..0x0070BC83 with the fields swapped: a placeable as the user is no creature, so `UseObject` orders
/// nothing (0x007F65B0): the handler does not reorder its fields.
#[test]
fn perform_use_object_0x0070bc60_a_user_that_is_no_creature_is_ordered_nothing() {
    let (mut w, creature_id, chest) = user_and_chest();
    perform_use_object(
        &mut crate::scripting::delivery::functions(&mut w).game,
        chest,
        creature_id,
        2,
    );
    assert!(w.orders(chest).unwrap().commands.is_empty());
    assert!(w.orders(creature_id).unwrap().commands.is_empty());
}

/// 0x0070BC64 then `UseObject`'s `CMP BX,0x4` (0x007F6586): an action whose low word is 4 is the attack
/// (`Orders::Attack`, 0x007F6410), whatever its high bits, not a use.
#[test]
fn perform_use_object_0x0070bc60_a_low_word_of_4_is_an_attack() {
    let (mut w, user, chest) = user_and_chest();
    perform_use_object(
        &mut crate::scripting::delivery::functions(&mut w).game,
        user,
        chest,
        0x0001_0004,
    );
    let commands = &w.orders(user).unwrap().commands;
    assert!(
        commands
            .iter()
            .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [chest])
    );
    assert!(commands.iter().all(|c| c.kind != crate::game::commands::USE_OBJECT));
}

/// Primary (0x007132B0, 0x00713350) and secondary (0x00713300, 0x00713390)
/// each share a core entry point for cursor and selected targets.
#[derive(Clone, Copy, Debug)]
enum Click {
    Primary,
    Secondary,
}

impl Click {
    const ALL: [Self; 2] = [Self::Primary, Self::Secondary];

    /// The click on `target`, through `host`'s tables.
    fn run(self, w: &mut crate::world::World, host: &Cursors, target: u32) {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = host;
        if matches!(self, Self::Secondary) {
            crate::gui::explore_actions::perform_secondary_action(&mut f.game, host, target);
        } else {
            crate::gui::explore_actions::perform_primary_action(&mut f.game, host, target);
        }
    }
}

/// The target's primary (or secondary) kind is carried out: a hostile gives 4, so the selected member is ordered to
/// attack it and has it as its attack target.
#[test]
fn the_click_handlers_attack_a_hostile() {
    for click in Click::ALL {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let foe = foe(&mut w, area);
        click.run(&mut w, &Cursors::default(), foe);
        assert!(
            w.orders(hero)
                .unwrap()
                .commands
                .iter()
                .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [foe]),
            "the hero is ordered to attack for {click:?}"
        );
        assert_eq!(w.creature_data(hero).combat.attack_target(), Some(foe), "{click:?}");
    }
}

/// The primary click and the default action use a placeable by its Action0, not its Action1 (`PUSH 0x0`); the
/// secondary click and the secondary action on the target by its Action1, not its Action0 (`PUSH 0x1`).
#[test]
fn the_click_handlers_use_a_placeable_by_the_action_of_their_slot() {
    for (click, action0, action1, used) in [
        (Click::Primary, 3, 5, 3),
        (Click::Secondary, 3, 5, 5),
        (Click::Secondary, 5, 3, 3),
    ] {
        let (mut w, area) = controlled_world();
        let hero = w.hero();
        let chest = offering(&mut w, area, action0, action1);
        click.run(&mut w, &Cursors::default(), chest);
        let queued = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
        assert_eq!(queued.kind, crate::game::commands::USE_OBJECT, "{click:?}");
        assert_eq!(queued.objects, [chest], "{click:?}");
        assert_eq!(queued.ints, [used], "{click:?}");
    }
}

/// 0x0071331D..0x0071332B: a placeable whose Action1 is 4 (Destroy) gives the secondary kind 4, so the selected
/// member is ordered to attack it, not to use it.
#[test]
fn perform_secondary_action_0x00713300_attacks_a_placeable_whose_action1_is_destroy() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let barrel = offering(&mut w, area, 3, 4);
    Click::Secondary.run(&mut w, &Cursors::default(), barrel);
    assert!(
        w.orders(hero)
            .unwrap()
            .commands
            .iter()
            .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [barrel]),
        "the hero is ordered to attack"
    );
    assert!(
        !w.orders(hero)
            .unwrap()
            .commands
            .iter()
            .any(|c| c.kind == crate::game::commands::USE_OBJECT),
        "no use"
    );
    assert_eq!(w.creature_data(hero).combat.attack_target(), Some(barrel));
}

/// 0x0071336C calls GetPrimaryActionKind, not the secondary: a stealthed hostile gives 0, so the default action
/// orders no attack. 0x007133AC calls GetSecondaryActionKind, which tests no stealth: the same hostile still gives
/// 4 and is attacked by the secondary action on the target.
#[test]
fn the_stealth_bars_the_default_action_and_not_the_secondary_action_on_the_target() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let foe = foe(&mut w, area);
    w.creature_data_mut(foe).concealment.stealth_mode = 1;
    Click::Primary.run(&mut w, &Cursors::default(), foe);
    assert!(
        w.orders(hero).unwrap().commands.is_empty(),
        "the default action does nothing"
    );
    assert_eq!(w.creature_data(hero).combat.attack_target(), None);
    Click::Secondary.run(&mut w, &Cursors::default(), foe);
    assert!(
        w.orders(hero)
            .unwrap()
            .commands
            .iter()
            .any(|c| c.kind == crate::game::commands::ATTACK && c.objects == [foe])
    );
    assert_eq!(w.creature_data(hero).combat.attack_target(), Some(foe));
}

/// Each click handler skips missing objects and does nothing for the controlled creature.
#[test]
fn the_click_handlers_do_nothing_on_missing_or_controlled_objects() {
    for click in Click::ALL {
        let (mut w, _) = controlled_world();
        let hero = w.hero();
        for id in [crate::scripting::value::OBJECT_INVALID, 0x0BAD_0001, hero] {
            click.run(&mut w, &Cursors::default(), id);
            assert!(w.orders(hero).unwrap().commands.is_empty(), "{click:?} {id}");
            assert_eq!(w.creature_data(hero).combat.attack_target(), None, "{click:?} {id}");
            assert_eq!(w.party_state().selection.ids(), [hero], "{click:?} {id}");
        }
    }
}

/// 0x0071331D and 0x007133AC do nothing on a party member even when it has a conversation.
#[test]
fn the_secondary_click_does_nothing_on_a_member() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let member = bystander(&mut w, area);
    set_follower_state(&mut w, member, 1);
    let host = Cursors { talkers: vec![member] };
    for target in [member, hero] {
        Click::Secondary.run(&mut w, &host, target);
        for id in [hero, member] {
            assert!(w.orders(id).unwrap().commands.is_empty());
            assert_eq!(w.creature_data(id).combat.attack_target(), None);
        }
        assert_eq!(w.party_state().selection.ids(), [hero]);
    }
}

/// `kind` carried out on `target` (GameModeExplore::PerformActionOnTarget 0x00712830), `secondary` its third
/// argument, with `data` for the tables.
fn perform(w: &mut crate::world::World, data: &dyn crate::world::game::Data, target: u32, kind: i32, secondary: bool) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data;
    crate::gui::explore_actions::perform_action_on_target(&mut f.game, target, kind, secondary);
}

/// commands.gda, for the orders of a talk or an attack.
fn gda() -> &'static dyn crate::world::game::Data {
    &crate::game::commands::queue::CommandsGda
}

/// The hero (controlled, first) and a second member, both selected.
fn two_selected(w: &mut crate::world::World, area: u32) -> (u32, u32) {
    let hero = w.hero();
    let second = bystander(w, area);
    set_follower_state(w, second, 1);
    w.party_state_mut().selection.put(&[hero, second]);
    (hero, second)
}

/// Bars `member`'s orders: an effect with `FLAG_DISABLE_INPUT` (0x80, the filter `PUSH 0x80` at 0x007128D5).
fn bar_orders(w: &mut crate::world::World, member: u32) {
    w.effects_mut(member).unwrap().push(crate::game::effects::EffectData {
        flags: crate::game::effects::FLAG_DISABLE_INPUT,
        ..crate::game::effects::EffectData::default()
    });
}

fn kinds_queued(w: &crate::world::World, c: u32) -> Vec<i32> {
    w.orders(c).unwrap().commands.iter().map(|q| q.kind).collect()
}

/// After a talk (0x00712B42) and a use (0x00712D0F) the explore controller calls
/// Stub::NoOp_8 (0x00738C90). Exercise both orders with an actual action in the use slot.
#[test]
fn the_camera_and_poses_stay_put_after_a_talk_or_a_use() {
    use crate::game::commands::{START_CONVERSATION, USE_OBJECT};
    use crate::gui::explore_actions::{KIND_TALK, KIND_USE};
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let npc = bystander(&mut w, area);
    let chest = offering(&mut w, area, 1, 0);
    *w.layout_origin_mut() = Some(Vec3::new(3.0, 4.0, 5.0));
    let poses = |w: &crate::world::World| {
        [hero, npc, chest].map(|id| {
            let o = w.place(id).unwrap();
            (o.position, o.orientation)
        })
    };
    let before = poses(&w);
    for (target, kind, command) in [(npc, KIND_TALK, START_CONVERSATION), (chest, KIND_USE, USE_OBJECT)] {
        w.orders_mut(hero).unwrap().commands.clear();
        perform(&mut w, &Cursors::default(), target, kind, false);
        let queued = last_queued(&w, hero);
        assert_eq!((queued.kind, queued.objects), (command, vec![target]));
        assert_eq!(w.layout_origin(), Some(Vec3::new(3.0, 4.0, 5.0)));
        assert!(w.told::<crate::game::effects::CameraShakeApplied>().is_empty());
        assert_eq!(poses(&w), before);
    }
}

/// 0x007128E7 / 0x007128F6: kind 3 with no member able to take orders orders nothing.
#[test]
fn perform_action_on_target_0x00712830_talk_with_no_member_orders_nothing() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let npc = bystander(&mut w, area);
    bar_orders(&mut w, hero);
    perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
    assert!(w.orders(hero).unwrap().commands.is_empty());
    w.party_state_mut().selection.put(&[]);
    perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
    assert!(w.orders(hero).unwrap().commands.is_empty());
}

/// 0x0071290C `operator[](0)`: only the first filtered member talks; a barred first member is passed over for the
/// next.
#[test]
fn perform_action_on_target_0x00712830_talk_is_the_first_filtered_members_alone() {
    let (mut w, area) = controlled_world();
    let (hero, second) = two_selected(&mut w, area);
    let npc = bystander(&mut w, area);
    perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
    assert_eq!(kinds_queued(&w, hero), [crate::game::commands::START_CONVERSATION]);
    assert_eq!(last_queued(&w, hero).objects, [npc]);
    assert!(kinds_queued(&w, second).is_empty());
    w.orders_mut(hero).unwrap().commands.clear();
    bar_orders(&mut w, hero);
    perform(&mut w, gda(), npc, crate::gui::explore_actions::KIND_TALK, false);
    assert!(kinds_queued(&w, hero).is_empty());
    assert_eq!(kinds_queued(&w, second), [crate::game::commands::START_CONVERSATION]);
}

/// 0x00712B70..0x00712C0F: kind 4 orders every filtered member to attack the target (ATTACK, object 0 the target).
/// 0x00712BDF..0x00712C05: after its order each member's attack target (combat data +4) is the target.
#[test]
fn perform_action_on_target_0x00712830_attack_orders_every_member() {
    let (mut w, area) = controlled_world();
    let (hero, second) = two_selected(&mut w, area);
    let enemy = foe(&mut w, area);
    perform(&mut w, gda(), enemy, crate::gui::explore_actions::KIND_ATTACK, false);
    for m in [hero, second] {
        let q = last_queued(&w, m);
        assert_eq!((q.kind, q.objects), (crate::game::commands::ATTACK, vec![enemy]));
        assert_eq!(
            w.creature_data(m).combat.attack_target(),
            Some(enemy),
            "{m} attack target"
        );
    }
}

/// 0x00712B60 `PUSH 0x80`: a member whose effects bar orders is neither ordered nor given the attack target.
#[test]
fn perform_action_on_target_0x00712830_attack_skips_a_barred_member() {
    let (mut w, area) = controlled_world();
    let (hero, second) = two_selected(&mut w, area);
    let enemy = foe(&mut w, area);
    bar_orders(&mut w, second);
    perform(&mut w, gda(), enemy, crate::gui::explore_actions::KIND_ATTACK, false);
    assert_eq!(w.creature_data(hero).combat.attack_target(), Some(enemy));
    assert!(w.orders(second).unwrap().commands.is_empty());
    assert_eq!(w.creature_data(second).combat.attack_target(), None);
}

/// 0x00712D1E..0x00712D45: kind 5 selects the target alone (`CCParty::Select(target, 0)`). 0x00712D57..0x00712D7C:
/// kind 6 takes the target out of the selection (`CCParty::Deselect`), the rest kept.
#[test]
fn perform_action_on_target_0x00712830_select_selects_the_target_alone_and_deselect_takes_it_out() {
    let (mut w, area) = controlled_world();
    let member = bystander(&mut w, area);
    set_follower_state(&mut w, member, 1);
    perform(&mut w, gda(), member, crate::gui::explore_actions::KIND_SELECT, false);
    assert_eq!(w.party_state().selection.ids(), [member]);
    let (mut w, area) = controlled_world();
    let (hero, second) = two_selected(&mut w, area);
    perform(&mut w, gda(), second, crate::gui::explore_actions::KIND_DESELECT, false);
    assert_eq!(w.party_state().selection.ids(), [hero]);
}

/// 0x00712C81..0x00712CD4: kind 8 on a placeable orders the first member to use it with its action for the third
/// argument: Action0 with 0, Action1 with 1; the second member is not ordered.
#[test]
fn perform_action_on_target_0x00712830_use_takes_the_placeables_action_by_the_third_argument() {
    let (mut w, area) = controlled_world();
    let (hero, second) = two_selected(&mut w, area);
    let host = Cursors::default();
    for (secondary, action) in [(false, 3), (true, 5)] {
        let chest = offering(&mut w, area, 3, 5);
        w.orders_mut(hero).unwrap().commands.clear();
        perform(&mut w, &host, chest, crate::gui::explore_actions::KIND_USE, secondary);
        let q = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
        assert_eq!(
            (q.kind, q.objects, q.ints),
            (crate::game::commands::USE_OBJECT, vec![chest], vec![action])
        );
        assert!(w.orders(second).unwrap().commands.is_empty());
    }
}

/// 0x00712C9A `TEST AX,AX / JZ`: an action of 0 for the slot asked orders no use.
#[test]
fn perform_action_on_target_0x00712830_use_with_action_0_orders_nothing() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let host = Cursors::default();
    let chest = offering(&mut w, area, 3, 0);
    perform(&mut w, &host, chest, crate::gui::explore_actions::KIND_USE, true);
    assert!(w.orders(hero).unwrap().commands.is_empty());
    let other = offering(&mut w, area, 0, 5);
    perform(&mut w, &host, other, crate::gui::explore_actions::KIND_USE, false);
    assert!(w.orders(hero).unwrap().commands.is_empty());
}

/// 0x00712C14..0x00712C53: kind 8 on a dead creature whose bag link names a placeable in the world uses the bag,
/// with the bag's action.
#[test]
fn perform_action_on_target_0x00712830_use_on_a_corpse_uses_its_body_bag() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let corpse = looted_corpse(&mut w, area);
    let bag = w.creature_data(corpse).corpse.body_bag.unwrap();
    perform(
        &mut w,
        &Cursors::default(),
        corpse,
        crate::gui::explore_actions::KIND_USE,
        false,
    );
    let q = w.orders(hero).unwrap().commands.back().cloned().expect("a use queued");
    assert_eq!(
        (q.kind, q.objects, q.ints),
        (crate::game::commands::USE_OBJECT, vec![bag], vec![1])
    );
}

/// 0x00712C3D / 0x00712C4D: a dead creature with no bag link, or a link to an object no longer in the world, stays
/// the target; a creature's slot 0x100 answers 0, so no use is ordered.
#[test]
fn perform_action_on_target_0x00712830_use_on_a_corpse_without_a_bag_orders_nothing() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let corpse = looted_corpse(&mut w, area);
    for link in [None, Some(0x0BAD_0005)] {
        w.creature_data_mut(corpse).corpse.body_bag = link;
        perform(
            &mut w,
            &Cursors::default(),
            corpse,
            crate::gui::explore_actions::KIND_USE,
            false,
        );
        assert!(w.orders(hero).unwrap().commands.is_empty(), "{link:?}");
    }
}

/// 0x00712C6C / 0x00712C7B: kind 8 with no member able to take orders orders nothing.
#[test]
fn perform_action_on_target_0x00712830_use_with_no_member_orders_nothing() {
    let (mut w, area) = controlled_world();
    let hero = w.hero();
    let chest = offering(&mut w, area, 3, 5);
    bar_orders(&mut w, hero);
    perform(
        &mut w,
        &Cursors::default(),
        chest,
        crate::gui::explore_actions::KIND_USE,
        false,
    );
    assert!(w.orders(hero).unwrap().commands.is_empty());
}

/// 0x007128B5 `CMP EAX,0x5 / JA` (the default 0x00712D8E): kinds 0, 1, 2, 7 and past 8 do nothing, on a hostile and
/// on a placeable alike: no order, no attack target, the selection as it was.
#[test]
fn perform_action_on_target_0x00712830_any_other_kind_does_nothing() {
    let (mut w, area) = controlled_world();
    let (hero, second) = two_selected(&mut w, area);
    let enemy = foe(&mut w, area);
    let chest = offering(&mut w, area, 3, 5);
    let host = Cursors::default();
    for kind in [
        crate::gui::explore_actions::KIND_NONE,
        1,
        2,
        crate::gui::explore_actions::KIND_ITEM,
        9,
        crate::gui::explore_actions::KIND_INVALID,
    ] {
        for target in [enemy, chest, second] {
            perform(&mut w, &host, target, kind, false);
            for m in [hero, second] {
                assert!(w.orders(m).unwrap().commands.is_empty(), "kind {kind}");
                assert_eq!(w.creature_data(m).combat.attack_target(), None);
            }
            assert_eq!(w.party_state().selection.ids(), [hero, second]);
        }
    }
}
