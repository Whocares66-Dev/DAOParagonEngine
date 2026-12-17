use super::*;
use crate::TABLE_ABILITIES;
use crate::game::commands::{ATTACK, CommandData, START_CONVERSATION};
use crate::math::Vec3;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

struct Host {
    talkers: Vec<u32>,
}

impl ActionHost for Host {
    fn data(&self) -> &dyn Data {
        &crate::game::commands::queue::CommandsGda
    }
    fn has_conversation(&self, creature: u32) -> bool {
        self.talkers.contains(&creature)
    }
}

/// The orders through the script functions, commands.gda's add behaviours the install's.
fn act(w: &mut World, target: u32, kind: i32) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &crate::game::commands::queue::CommandsGda;
    perform_action_on_target(&mut f.game, target, kind, false);
}

fn select_hostile(w: &mut World, target: u32) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &crate::game::commands::queue::CommandsGda;
    select_hostile_under_cursor(&mut f.game, &host(), target);
}

/// Each creature's cached IsHostile (+0x4E8) as its load writes it (`CCCreature::OnGroupChanged` 0x006B8250, from
/// `ReadFields` 0x006C0833), once the test's groups and their hostility are set.
fn recache(w: &mut World) {
    for id in w.ids() {
        if w.get(id).is_some_and(|o| o.kind == ObjectType::Creature) {
            crate::game::combat::perception::cache_hostility(w, id);
        }
    }
}

fn host() -> Host {
    Host { talkers: Vec::new() }
}

/// A world with a hero in the party, selected and controlled.
fn party_of_one() -> (World, u32) {
    let mut w = World::default();
    let area = w.module();
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(&mut w, hero, 1);
    crate::game::party::selection::set_selection_list(&mut w, &[hero], true);
    (w, hero)
}

fn creature(w: &mut World, tag: &str, group: i32) -> u32 {
    let area = w.module();
    let c = w.add(ObjectType::Creature, tag, tag, area, Vec3::new(5.0, 0.0, 0.0));
    w.standing_mut(c).unwrap().allegiance.group = group;
    c
}

/// `0070cbab LEA ECX,[ESI+0x4e8] / CALL 0x00838210`: the primary kind reads the creature's cached IsHostile byte as
/// it was last stored, not the groups' hostility now: a change of the groups' matrix is not seen until the byte is
/// cached again, and the read itself stores nothing.
#[test]
fn the_primary_click_reads_the_cached_hostile_byte_as_stored() {
    let (mut w, hero) = party_of_one();
    let hero_group = w.standing(hero).unwrap().allegiance.group;
    let foe = creature(&mut w, "foe", hero_group + 1);
    w.set_group_hostility(hero_group, hero_group + 1, 1);
    recache(&mut w);
    let host = host();
    w.set_group_hostility(hero_group, hero_group + 1, 0);
    for _ in 0..2 {
        assert_eq!(
            get_primary_action_kind(&w, &host, foe),
            KIND_ATTACK,
            "the byte still says hostile"
        );
    }
    assert!(is_hostile(&w, foe));
    recache(&mut w);
    assert_ne!(get_primary_action_kind(&w, &host, foe), KIND_ATTACK);
    assert!(!is_hostile(&w, foe));
}

/// An attack order reaches every selected member, clears what each was doing, and marks the target at once.
#[test]
fn an_attack_is_ordered_of_every_selected_member() {
    let (mut w, hero) = party_of_one();
    let second = creature(&mut w, "second", 0);
    crate::game::party::membership::set_follower_state(&mut w, second, 1);
    crate::game::party::selection::set_selection_list(&mut w, &[hero, second], true);
    let foe = creature(&mut w, "foe", 5);
    act(&mut w, foe, KIND_ATTACK);
    for m in [hero, second] {
        assert_eq!(
            w.orders(m)
                .unwrap()
                .commands
                .back()
                .map(|c| (c.kind, c.objects.clone())),
            Some((ATTACK, vec![foe]))
        );
        assert_eq!(w.creature_data(m).combat.attack_target(), Some(foe));
    }
}

/// `Orders::Attack` (0x007F6410) puts the attack in front of what the member had queued, after a soft clear: a
/// static command (an effect's, a knockdown's) survives the click, and the order is the player's
/// (PLAYER_COMMAND_ADDED).
#[test]
fn an_attack_order_goes_in_front_and_spares_static_commands() {
    let (mut w, hero) = party_of_one();
    let foe = creature(&mut w, "foe", 5);
    let mut held = CommandData {
        kind: crate::game::commands::WAIT,
        ..CommandData::default()
    };
    held.is_static = true;
    w.orders_mut(hero).unwrap().commands.push_back(held);
    act(&mut w, foe, KIND_ATTACK);
    let o = w.orders(hero).unwrap();
    let kinds: Vec<i32> = o.commands.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ATTACK, crate::game::commands::WAIT]);
    assert!(o.commands[0].player_issued);
    let raised: Vec<i32> = w.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
    assert!(raised.contains(&crate::game::commands::PLAYER_COMMAND_ADDED) && raised.contains(&ORDER_RECEIVED));
}

/// `Orders::Talk` (0x007F64C0): the conversation is not the player's command (no PLAYER_COMMAND_ADDED), and a
/// target at AI level 0 is woken to 1 so it is updated while the speaker walks to it; a locked level is left.
#[test]
fn a_talk_wakes_its_target_and_is_not_a_player_command() {
    let (mut w, hero) = party_of_one();
    let npc = creature(&mut w, "npc", 0);
    w.activity_mut(npc).unwrap().ai_level.level = 0;
    act(&mut w, npc, KIND_TALK);
    assert_eq!(w.activity(npc).unwrap().ai_level.level, 1);
    let order = w.orders(hero).unwrap().commands.back().cloned().unwrap();
    assert_eq!(order.kind, START_CONVERSATION);
    assert!(!order.player_issued);
    let raised: Vec<i32> = w.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
    assert!(!raised.contains(&crate::game::commands::PLAYER_COMMAND_ADDED));
    // A pinned level stays.
    let pinned = creature(&mut w, "pinned", 0);
    crate::ai::ai_level::set_ai_level(&mut w, pinned, 0);
    act(&mut w, pinned, KIND_TALK);
    assert_eq!(w.activity(pinned).unwrap().ai_level.level, 0);
}

/// The order's events run at once on the ordered creature's script, as `CCObject::RunEventScript` (0x00698960) runs
/// them: PLAYER_COMMAND_ADDED (`0073cdd1 CALL 0x00698960`) and ORDER_RECEIVED (`Orders::OrderReceived` 0x007F6370)
/// are delivered inside the click, none left for the dispatcher.
#[test]
fn an_orders_events_run_at_once_on_the_scripts() {
    struct NoScripts;
    impl crate::scripting::events::Scripts for NoScripts {
        fn load(&mut self, _: &str) -> Option<std::sync::Arc<crate::scripting::machine::Script>> {
            None
        }
    }
    let (mut w, hero) = party_of_one();
    w.script_state_mut(hero).unwrap().script = "player_core".into();
    let foe = creature(&mut w, "foe", 5);
    let mut scripts = NoScripts;
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = &crate::game::commands::queue::CommandsGda;
    f.game.scripts = Some(&mut scripts);
    perform_action_on_target(&mut f.game, foe, KIND_ATTACK, false);
    let log = f.game.take_printed();
    drop(f);
    for kind in [crate::game::commands::PLAYER_COMMAND_ADDED, ORDER_RECEIVED] {
        assert!(
            log.iter()
                .any(|l| l.starts_with(&format!("no script player_core for event {kind} "))),
            "{kind}: {log:?}"
        );
    }
    let queued: Vec<i32> = w.take_due_for_test().into_iter().map(|(_, e)| e.kind).collect();
    assert!(!queued.contains(&ORDER_RECEIVED) && !queued.contains(&crate::game::commands::PLAYER_COMMAND_ADDED));
}

/// A talk is the first selected member's alone, and a second click does not queue a second conversation.
#[test]
fn a_talk_is_one_conversation_of_the_first_member() {
    let (mut w, hero) = party_of_one();
    let second = creature(&mut w, "second", 0);
    crate::game::party::membership::set_follower_state(&mut w, second, 1);
    crate::game::party::selection::set_selection_list(&mut w, &[hero, second], true);
    let npc = creature(&mut w, "npc", 0);
    for _ in 0..2 {
        act(&mut w, npc, KIND_TALK);
    }
    assert_eq!(w.orders(hero).unwrap().commands.len(), 1);
    assert!(w.orders(second).unwrap().commands.is_empty());
}

/// The hero and a second member, both selected (the hero controlled), and two hostiles, `foe` (the cursor's) and
/// `other`, their groups set hostile and the byte cached.
fn two_selected_and_two_foes() -> (World, u32, u32, u32, u32) {
    let (mut w, hero) = party_of_one();
    let hero_group = w.standing(hero).unwrap().allegiance.group;
    let second = creature(&mut w, "second", hero_group);
    crate::game::party::membership::set_follower_state(&mut w, second, 1);
    crate::game::party::selection::set_selection_list(&mut w, &[hero, second], true);
    let foe = creature(&mut w, "foe", hero_group + 1);
    let other = creature(&mut w, "other", hero_group + 1);
    w.set_group_hostility(hero_group, hero_group + 1, 1);
    recache(&mut w);
    assert_eq!(crate::game::party::selection::controlled(w.party_state()), hero);
    (w, hero, second, foe, other)
}

fn attacking(target: u32) -> CommandData {
    CommandData {
        kind: ATTACK,
        objects: vec![target],
        ..CommandData::default()
    }
}

fn ordered_to_attack(w: &World, member: u32, target: u32) -> bool {
    w.orders(member)
        .unwrap()
        .commands
        .iter()
        .any(|c| c.kind == ATTACK && c.objects == [target])
}

/// 0x00712E41 / 0x00712ED4: every selected member not barred gets the cursor's object as its attack target (combat
/// data +4). 0x00712E8E: with the controlled creature going for no hostile, no primary action is sent: nothing is
/// queued.
#[test]
fn select_hostile_under_cursor_0x00712de0_marks_every_selected_member() {
    let (mut w, hero, second, foe, _) = two_selected_and_two_foes();
    select_hostile(&mut w, foe);
    for m in [hero, second] {
        assert_eq!(w.creature_data(m).combat.attack_target(), Some(foe));
        assert!(w.orders(m).unwrap().commands.is_empty());
    }
}

/// 0x00712E2D `PUSH 0x80`: a selected member whose effects bar input (`FLAG_DISABLE_INPUT`) is left out, its attack
/// target as it was.
#[test]
fn select_hostile_under_cursor_0x00712de0_skips_a_member_barred_from_orders() {
    let (mut w, hero, second, foe, _) = two_selected_and_two_foes();
    w.effects_mut(second).unwrap().push(crate::game::effects::EffectData {
        flags: crate::game::effects::FLAG_DISABLE_INPUT,
        ..crate::game::effects::EffectData::default()
    });
    select_hostile(&mut w, foe);
    assert_eq!(w.creature_data(hero).combat.attack_target(), Some(foe));
    assert_eq!(w.creature_data(second).combat.attack_target(), None);
}

/// 0x00712E7E / 0x00712EAC: the controlled creature going for a hostile, the primary action under the cursor is
/// performed: every selected member, fighting or not, is ordered to attack the cursor's object, and each is marked
/// too (0x00712EC2 is reached after the send).
#[test]
fn select_hostile_under_cursor_0x00712de0_attacks_with_all_when_the_controlled_one_fights() {
    let (mut w, hero, second, foe, other) = two_selected_and_two_foes();
    w.orders_mut(hero).unwrap().current = Some(attacking(other));
    select_hostile(&mut w, foe);
    for m in [hero, second] {
        assert!(ordered_to_attack(&w, m, foe), "member {m} ordered to attack");
        assert_eq!(w.creature_data(m).combat.attack_target(), Some(foe));
    }
}

/// 0x00712E7E: it is the controlled creature's hostile target that is asked for, not the member's: a selected
/// member going for a hostile while the controlled one is not brings no order.
#[test]
fn select_hostile_under_cursor_0x00712de0_asks_the_controlled_creature_not_the_member() {
    let (mut w, hero, second, foe, other) = two_selected_and_two_foes();
    w.orders_mut(second).unwrap().current = Some(attacking(other));
    select_hostile(&mut w, foe);
    for m in [hero, second] {
        assert!(w.orders(m).unwrap().commands.is_empty());
        assert_eq!(w.creature_data(m).combat.attack_target(), Some(foe));
    }
}

/// 0x00712E56 / 0x00712E67: with nobody selected the loop never runs: no order even though the controlled creature
/// fights, and no attack target written.
#[test]
fn select_hostile_under_cursor_0x00712de0_does_nothing_with_no_selection() {
    let (mut w, hero, _, foe, other) = two_selected_and_two_foes();
    w.orders_mut(hero).unwrap().current = Some(attacking(other));
    w.party_state_mut().selection.put(&[]);
    select_hostile(&mut w, foe);
    assert!(w.orders(hero).unwrap().commands.is_empty());
    assert_eq!(w.creature_data(hero).combat.attack_target(), None);
}

/// After a talk (0x00712B42) and after a use (0x00712D0F) the explore camera controller's slot 0x28 is
/// `Stub::NoOp_8` (0x00738C90, a bare `RET 0x8`): the click leaves the camera as it was. The focus the host wrote
/// stands, no shake is raised, and neither the member nor the target is moved or turned for it.
#[test]
fn the_camera_does_nothing_after_a_talk_or_a_use() {
    let (mut w, hero) = party_of_one();
    let npc = creature(&mut w, "npc", 0);
    let area = w.module();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 2.0, 0.0));
    *w.layout_origin_mut() = Some(Vec3::new(3.0, 4.0, 5.0));
    let pose = |w: &World, id: u32| {
        let o = w.place(id).unwrap();
        (o.position, o.orientation)
    };
    let before = [pose(&w, hero), pose(&w, npc), pose(&w, chest)];
    act(&mut w, npc, KIND_TALK);
    act(&mut w, chest, KIND_USE);
    assert_eq!(w.layout_origin(), Some(Vec3::new(3.0, 4.0, 5.0)));
    assert!(w.told::<crate::game::effects::CameraShakeApplied>().is_empty());
    assert_eq!([pose(&w, hero), pose(&w, npc), pose(&w, chest)], before);
}

/// An ability whose abi_base `ProcessWithEvent` is [`IMMEDIATE`].
const CRAFT: i32 = 40;
/// A plain ability: no `ProcessWithEvent`, `Condition_Group` [`GROUP`].
const STRIKE: i32 = 41;
/// A mode of `Condition_Group` [`GROUP`].
const STANCE: i32 = 42;
/// The event type `CRAFT`'s row names.
const IMMEDIATE: i32 = 101;
const GROUP: i32 = 7;

/// commands.gda, and abi_base's `ProcessWithEvent` and `Condition_Group` for the abilities above.
struct Orders;

impl Data for Orders {
    fn m2da_int(&self, table: i32, column: &str, row: i32, s: &str) -> Option<i32> {
        match (table, column, row) {
            (TABLE_ABILITIES, "ProcessWithEvent", CRAFT) => Some(IMMEDIATE),
            (TABLE_ABILITIES, "ProcessWithEvent", _) => Some(0),
            (TABLE_ABILITIES, "Condition_Group", STRIKE | STANCE) => Some(GROUP),
            (TABLE_ABILITIES, _, _) => None,
            _ => crate::game::commands::queue::CommandsGda.m2da_int(table, column, row, s),
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == TABLE_ABILITIES && column == "BlendTree" && row == STANCE).then(|| TREE.to_owned())
    }
}

/// `STANCE`'s abi_base `BlendTree`: its switch-off (0x006B9970), behind a queued command, takes it off at once,
/// which shows the switch-off ran.
const TREE: &str = "stance_tree";

fn trees_off(w: &World, c: u32) -> Vec<String> {
    w.creature_data(c)
        .blend_tree_changes
        .iter()
        .map(|t| t.tree.clone())
        .collect()
}

/// A living hero (health above 0: slot 0x1D0 answers 0).
fn living() -> (World, u32) {
    let (mut w, hero) = party_of_one();
    w.set_dead_for_test(hero, false);
    w.take_due_for_test();
    (w, hero)
}

fn order(w: &mut World, ability: i32, creature: u32, item: u32, target: u32, point: Option<Vec3>) -> AbilityOrder {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &Orders;
    use_ability(&mut f.game, ability, creature, item, target, point)
}

fn due(w: &mut World) -> Vec<EventData> {
    w.take_due_for_test().into_iter().map(|(_, e)| e).collect()
}

fn kinds(w: &World, c: u32) -> Vec<i32> {
    w.orders(c).unwrap().commands.iter().map(|c| c.kind).collect()
}

fn an_item(w: &mut World, damaged: bool) -> u32 {
    let area = w.module();
    let item = w.add(ObjectType::Item, "potion", "potion", area, Vec3::ZERO);
    let mut data = crate::game::items::ItemData::of(&Default::default());
    data.damaged = damaged.into();
    data.stack = 1;
    w.insert_part(item, data);
    item
}

#[test]
fn use_ability_0x007f6690_does_nothing_for_ability_zero() {
    // TEST EBX, EBX / JZ at 0x007F66BD: before the creature is looked up.
    let (mut w, hero) = living();
    let foe = creature(&mut w, "foe", 5);
    assert_eq!(order(&mut w, 0, hero, OBJECT_INVALID, foe, None), AbilityOrder::Nothing);
    assert!(due(&mut w).is_empty());
    assert!(kinds(&w, hero).is_empty());
}

#[test]
fn use_ability_0x007f6690_does_nothing_for_no_creature_or_a_dead_one() {
    // GetCreatureById null (0x007F66D7); slot 0x1D0 answering 1 (0x007F66EC): no ORDER_RECEIVED, no command.
    let (mut w, hero) = living();
    let area = w.module();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    for who in [chest, 9999] {
        assert_eq!(
            order(&mut w, STRIKE, who, OBJECT_INVALID, hero, None),
            AbilityOrder::Nothing
        );
        assert!(due(&mut w).is_empty());
    }
    w.set_dead_for_test(hero, true);
    assert_eq!(
        order(&mut w, STRIKE, hero, OBJECT_INVALID, hero, None),
        AbilityOrder::Nothing
    );
    assert!(due(&mut w).is_empty());
    assert!(kinds(&w, hero).is_empty());
}

#[test]
fn use_ability_0x007f6690_sends_order_received_with_the_target_first() {
    // Orders::OrderReceived (0x007F66F8) ahead of the queueing's PLAYER_COMMAND_ADDED, and even where the item
    // stops the order.
    let (mut w, hero) = living();
    let foe = creature(&mut w, "foe", 5);
    order(&mut w, STRIKE, hero, OBJECT_INVALID, foe, None);
    let events = due(&mut w);
    assert_eq!(events[0].kind, ORDER_RECEIVED);
    assert_eq!((events[0].creator, events[0].target), (hero, foe));
    assert!(
        events
            .iter()
            .any(|e| e.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
    );
    let broken = an_item(&mut w, true);
    order(&mut w, STRIKE, hero, broken, foe, None);
    let events = due(&mut w);
    assert_eq!(events.iter().map(|e| e.kind).collect::<Vec<_>>(), [ORDER_RECEIVED]);
}

#[test]
fn use_ability_0x007f6690_switches_a_mode_on_off_and_queues_nothing() {
    // VectorContains over the stats' +0xF8 (0x007F671A) to SwitchModalAbilityOff (0x006B9970): the mode's tree
    // taken off (by a static command queued in front of what waits, none being under way), no USE_ABILITY queued
    // and the queue not cleared, and the item check not reached (a broken item does not stop it).
    let (mut w, hero) = living();
    w.creature_data_mut(hero).modal.push(STANCE);
    w.orders_mut(hero).unwrap().commands.push_back(CommandData {
        kind: crate::game::commands::WAIT,
        ..CommandData::default()
    });
    let broken = an_item(&mut w, true);
    assert_eq!(order(&mut w, STANCE, hero, broken, hero, None), AbilityOrder::ModeOff);
    assert!(trees_off(&w, hero).is_empty());
    assert_eq!(w.orders(hero).unwrap().commands[0].strings, [TREE]);
    let events = due(&mut w);
    assert_eq!(events[0].kind, ORDER_RECEIVED);
    assert!(
        !events
            .iter()
            .any(|e| e.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
    );
    assert_eq!(
        kinds(&w, hero),
        [crate::game::commands::PLAY_ANIMATION, crate::game::commands::WAIT]
    );
}

#[test]
fn use_ability_0x007f6690_stops_at_an_item_the_creature_cannot_use() {
    // GetItemById found and ForScript_CanUseItem false (0x007F674E): no event, no command. An id that is no item
    // skips the check (0x007F6742) and the order is queued with it as object 1.
    let (mut w, hero) = living();
    let broken = an_item(&mut w, true);
    assert_eq!(order(&mut w, CRAFT, hero, broken, hero, None), AbilityOrder::Nothing);
    assert!(!due(&mut w).iter().any(|e| e.kind == IMMEDIATE));
    assert_eq!(order(&mut w, STRIKE, hero, broken, hero, None), AbilityOrder::Nothing);
    assert!(kinds(&w, hero).is_empty());
    let whole = an_item(&mut w, false);
    assert_eq!(order(&mut w, STRIKE, hero, whole, hero, None), AbilityOrder::Queued);
    assert_eq!(w.orders(hero).unwrap().commands.back().unwrap().objects, [hero, whole]);
    let area = w.module();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    assert_eq!(order(&mut w, STRIKE, hero, chest, hero, None), AbilityOrder::Queued);
    assert_eq!(w.orders(hero).unwrap().commands.back().unwrap().objects, [hero, chest]);
}

/// `GameModeExplore::UseAbility` (0x00711680) with the test's abi_base, a script's aim up where `aim` is some (its
/// value only says so), and the cursor its end set.
fn explore_order(
    w: &mut World,
    aim: &mut Option<i32>,
    ability: i32,
    creature: u32,
    item: u32,
    target: u32,
    point: Option<Vec3>,
) -> (AbilityOrder, &'static str) {
    w.input_mut().aim.end();
    _ = w.input_mut().aim.take_ended_cursor();
    if aim.is_some() {
        w.input_mut()
            .aim
            .request_target(crate::gui::GameMode::Explore, 1, 4, 0.0, 1001, 2, String::new());
    }
    let order = {
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = &Orders;
        game_mode_explore_use_ability(&mut f.game, ability, creature, item, target, point)
    };
    *aim = w.input().aim.aim().map(|_| 1);
    (order, w.input_mut().aim.take_ended_cursor().unwrap_or_default())
}

#[test]
fn game_mode_explore_use_ability_0x00711680_passes_the_order_through_as_given() {
    // 0x00711689..0x007116AE: the five arguments pushed for Orders::UseAbility in the caller's order, so the
    // ability, creature, item, target and point land as USE_ABILITY's int 0, the queue's owner, object 1, object 0
    // and vector 0.
    let (mut w, hero) = living();
    let foe = creature(&mut w, "foe", 5);
    let whole = an_item(&mut w, false);
    let at = Vec3::new(1.0, 2.0, 3.0);
    let mut aim = Some(1);
    let (order, _) = explore_order(&mut w, &mut aim, STRIKE, hero, whole, foe, Some(at));
    assert_eq!(order, AbilityOrder::Queued);
    let queued = w.orders(hero).unwrap().commands.back().unwrap().clone();
    assert_eq!(queued.kind, crate::game::commands::USE_ABILITY);
    assert_eq!(queued.ints, [STRIKE]);
    assert_eq!(queued.objects, [foe, whole]);
    assert_eq!(queued.location.map(|l| l.position), Some(at));
    assert!(kinds(&w, foe).is_empty());
}

#[test]
fn game_mode_explore_use_ability_0x00711680_ends_the_aim_after_the_order() {
    // EndTargeting (0x007113F0) at 0x007116B5: the aim is gone and the standard cursor set, the order queued.
    let (mut w, hero) = living();
    let foe = creature(&mut w, "foe", 5);
    let mut aim = Some(1);
    let (order, cursor) = explore_order(&mut w, &mut aim, STRIKE, hero, OBJECT_INVALID, foe, None);
    assert_eq!(order, AbilityOrder::Queued);
    assert_eq!(kinds(&w, hero), [crate::game::commands::USE_ABILITY]);
    assert_eq!(aim, None);
    assert_eq!(cursor, crate::input::cursor::STANDARD);
}

#[test]
fn game_mode_explore_use_ability_0x00711680_ends_the_aim_whatever_the_order_did() {
    // No test between the order (0x007116AE) and EndTargeting (0x007116B5): ability 0, a dead creature, an item the
    // creature cannot use and a mode switched off all still end the aim.
    let (mut w, hero) = living();
    let foe = creature(&mut w, "foe", 5);
    let broken = an_item(&mut w, true);
    let mut aim = Some(1);
    assert_eq!(
        explore_order(&mut w, &mut aim, 0, hero, OBJECT_INVALID, foe, None),
        (AbilityOrder::Nothing, crate::input::cursor::STANDARD)
    );
    assert_eq!(aim, None);
    aim = Some(2);
    assert_eq!(
        explore_order(&mut w, &mut aim, STRIKE, hero, broken, foe, None),
        (AbilityOrder::Nothing, crate::input::cursor::STANDARD)
    );
    assert_eq!(aim, None);
    w.creature_data_mut(hero).modal.push(STANCE);
    aim = Some(3);
    assert_eq!(
        explore_order(&mut w, &mut aim, STANCE, hero, OBJECT_INVALID, hero, None),
        (AbilityOrder::ModeOff, crate::input::cursor::STANDARD)
    );
    assert_eq!(aim, None);
    w.set_dead_for_test(hero, true);
    // The queue as the mode's switching off (`SwitchModalAbilityOff` 0x006B9970) left it: the dead creature's order
    // adds nothing to it (0x007F66EC).
    let before = kinds(&w, hero);
    assert!(!before.contains(&crate::game::commands::USE_ABILITY));
    aim = Some(4);
    assert_eq!(
        explore_order(&mut w, &mut aim, STRIKE, hero, OBJECT_INVALID, foe, None),
        (AbilityOrder::Nothing, crate::input::cursor::STANDARD)
    );
    assert_eq!(aim, None);
    assert_eq!(kinds(&w, hero), before);
}

#[test]
fn game_mode_explore_use_ability_0x00711680_sets_the_standard_cursor_with_no_aim_up() {
    // EndTargeting (0x007113F0) has no test of the aim: with none up the cursor is still set to "standard".
    let (mut w, hero) = living();
    let mut aim = None;
    let (order, cursor) = explore_order(&mut w, &mut aim, STRIKE, hero, OBJECT_INVALID, hero, None);
    assert_eq!(order, AbilityOrder::Queued);
    assert_eq!(aim, None);
    assert_eq!(cursor, "standard");
}

#[test]
fn use_ability_0x007f6690_delivers_process_with_event_at_once_with_the_item() {
    // CRules::GetInt(1, ability, 0x57119DC9) found and not 0: a CScriptEvent of that type (+0x20), int 0 the
    // ability and object 0 the item, DeliverNow(creature, creature) (0x007F67D1); no command.
    let (mut w, hero) = living();
    let foe = creature(&mut w, "foe", 5);
    let kit = an_item(&mut w, false);
    assert_eq!(order(&mut w, CRAFT, hero, kit, foe, None), AbilityOrder::Event);
    let events = due(&mut w);
    let e = events.iter().find(|e| e.kind == IMMEDIATE).expect("the event");
    assert_eq!((e.creator, e.target), (hero, hero));
    assert_eq!(e.data.ints(), [CRAFT]);
    assert_eq!(e.data.objects(), [kit]);
    assert!(kinds(&w, hero).is_empty());
    // No item: object 0 is the id as passed.
    order(&mut w, CRAFT, hero, OBJECT_INVALID, foe, None);
    let events = due(&mut w);
    assert_eq!(
        events.iter().find(|e| e.kind == IMMEDIATE).unwrap().data.objects(),
        [OBJECT_INVALID]
    );
}

#[test]
fn use_ability_0x007f6690_queues_use_ability_with_target_item_and_point() {
    // CDataArrays: int 0 the ability, object 0 the target, object 1 the item, vector 0 the point
    // (0x007F67FB..0x007F682E), QueuePlayerCommand(25, .., 0) (0x007F683A).
    let (mut w, hero) = living();
    let point = Vec3::new(3.0, 4.0, 0.0);
    assert_eq!(
        order(&mut w, STRIKE, hero, OBJECT_INVALID, OBJECT_INVALID, Some(point)),
        AbilityOrder::Queued
    );
    let c = w.orders(hero).unwrap().commands.back().cloned().unwrap();
    assert_eq!(c.kind, crate::game::commands::USE_ABILITY);
    assert_eq!(c.ints, [STRIKE]);
    assert_eq!(c.objects, [OBJECT_INVALID, OBJECT_INVALID]);
    assert_eq!(c.location.map(|l| l.position), Some(point));
    // Nothing else is set: no float, no string.
    assert!(c.floats.is_empty());
    assert!(c.strings.is_empty());
    assert!(c.player_issued);
}

#[test]
fn use_ability_0x007f6690_queues_as_the_player_through_the_add_behaviour_and_modal_check() {
    // QueuePlayerCommand marks it the player's and commands.gda's row 25 clears what was queued; QueueCommand's
    // modal check (0x0073CEF3) switches off a mode of the ability's Condition_Group within the order.
    let (mut w, hero) = living();
    w.orders_mut(hero).unwrap().commands.push_back(CommandData {
        kind: crate::game::commands::WAIT,
        ..CommandData::default()
    });
    w.creature_data_mut(hero).modal.push(STANCE);
    assert_eq!(
        order(&mut w, STRIKE, hero, OBJECT_INVALID, hero, None),
        AbilityOrder::Queued
    );
    // The mode's tree comes off by a command of its own, queued (none is under way), then the order.
    assert_eq!(
        kinds(&w, hero),
        [
            crate::game::commands::PLAY_ANIMATION,
            crate::game::commands::USE_ABILITY
        ]
    );
    assert_eq!(w.orders(hero).unwrap().commands[0].strings, [TREE]);
    assert!(w.orders(hero).unwrap().commands[1].player_issued);
    assert!(
        due(&mut w)
            .iter()
            .any(|e| e.kind == crate::game::commands::PLAYER_COMMAND_ADDED)
    );
    assert!(
        trees_off(&w, hero).is_empty(),
        "the mode of the same group switched off by the queued command"
    );
}
