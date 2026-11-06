//! What a click, or the default and secondary action keys, does to a target in the explore mode, as `GameModeExplore` has it
//! (read 2026-11-06 in the GOG exe, over DAOLib dev/GUI.md "What the click does by target"):
//!
//! - **The kind** of action an object offers: `GetPrimaryActionKind` (0x0070CAD0) and `GetSecondaryActionKind` (0x0070CC50),
//!   by the object's type byte (+0x14): 6 a creature, 7 an item (kind 7, which nothing carries out), 10 a placeable;
//!   [`primary_kind`] and [`secondary_kind`].
//! - **Carrying it out**: `PerformActionOnTarget` (0x00712830), by the kind: 3 talks, 4 attacks, 5 selects, 6 deselects, 8 uses;
//!   [`perform_action_on_target`]. Its callers are the primary click under the cursor (0x007132B0), the secondary one (0x00713300),
//!   the default and secondary action messages on the selected target (`g_selectedTarget`; 0x00713350, 0x00713390), and
//!   `SelectHostileUnderCursor` (0x00712DE0, [`select_hostile_under_cursor`]).
//! - **A use by message** (`PerformUseObjectMessage` 0x0070BC60): `Orders::UseObject(user, object, action)` as sent, no
//!   kind, no checks ([`perform_use_object`]).
//!
//! The host answers what the world cannot: whether a creature has a conversation (its +0x860, the app's dialogue marks) and
//! the game data a placeable's action is read through.
//!
//! INFERRED (#169): a creature's byte +0x4E8 (hostile) is hostility to the controlled creature, as glow.rs takes it; a creature's
//! +0x7F0 is clear; a placeable's +0x42C (the byte the kinds test) is [`interactive`]; the combat word +0xC60[0] is the creature's
//! `combat_state`; a placeable's +0x2C4 (which turns an Action1 of 4 into 0) is clear. Not ported of `PerformActionOnTarget`: the
//! online-telemetry send of a talk (`SendOnlineTelemetry`, after the party picker name match: not needed), and the explore
//! camera controller's slot 0x28, which a talk (0x00712B04..0x00712B42) and a use (0x00712D09..0x00712D0F) call with the member and the
//! target's position: NOT NEEDED, it is `Stub::NoOp_8` 0x00738C90, a bare `ret 8`, in `CameraControllerExplore`'s table and in
//! `CameraControllerBase`'s (DAOLib dev/CAMERA.md, "After a talk or a use", read 2026-11-06 by lib-agent-3, [C]). The camera does
//! nothing after either.

use crate::commands::{ATTACK, CommandData, FLAG_PLAYER, START_CONVERSATION};
use crate::vm::value::OBJECT_INVALID;
use crate::world::game::Data;
use crate::world::interact::{interactive, use_order};
use crate::world::{ObjectType, World};

/// The kinds `GetPrimaryActionKind` and `GetSecondaryActionKind` answer, and `PerformActionOnTarget` switches on.
pub const KIND_NONE: i32 = 0;
/// A conversation with the creature.
pub const KIND_TALK: i32 = 3;
/// An attack on it.
pub const KIND_ATTACK: i32 = 4;
/// `CCParty::Select`: no kind answers it, a caller may give it.
pub const KIND_SELECT: i32 = 5;
/// `CCParty::Deselect`: likewise.
pub const KIND_DESELECT: i32 = 6;
/// An item's kind: `PerformActionOnTarget` has no case for it.
pub const KIND_ITEM: i32 = 7;
/// A use of the placeable, or of the corpse's bag.
pub const KIND_USE: i32 = 8;
/// Nothing, as 0, but the cursor shows it as invalid (0x0070CDA0): a party member where the click does not talk.
pub const KIND_INVALID: i32 = -1;

/// The effects flag that bars the player's orders (`GetSelectionFiltered(0x80, ..)`).
const BARS_ORDERS: i32 = 0x80;

/// What the host knows of a creature that the world does not.
pub trait ActionHost {
    /// The game data, for the effects' base flags and a placeable's action.
    fn data(&self) -> Option<&dyn Data>;

    /// Whether the creature has a conversation to start (`+0x860`, the byte the click's talk tests).
    fn has_conversation(&self, creature: u32) -> bool;
}

/// A creature's body bag with something to take (`CCCreature::HasLootableBodyBag` 0x006AB100), for the primary kind.
fn lootable_bag(world: &World, host: &dyn ActionHost, creature: u32) -> Option<u32> {
    crate::items::loot::lootable_body_bag(world, host.data(), creature)
}

/// The creature's body bag at all (`+0x790` not -1), for the secondary kind.
fn body_bag(world: &World, creature: u32) -> Option<u32> {
    Some(crate::combat::body_bag::body_bag(world, creature)).filter(|&b| b != OBJECT_INVALID)
}

/// Which of the two kinds is asked for: they differ for a party member, a corpse and a placeable.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Which {
    Primary,
    Secondary,
}

/// `GetPrimaryActionKind` (0x0070CAD0, ID 16224), the kind a click on `object` carries out.
///
/// A creature: the controlled one 0. A member of the party 3 (talk, to swap control) while the controlled creature's combat
/// word is 0, else -1. Another with +0x7F0 clear: a corpse 8 where it has a lootable bag, else 0; a hostile 4; one with a
/// conversation 3 (not in combat); else 0. An item 7. A placeable 8 when it is active and either action it offers is not 0.
pub fn primary_kind(world: &World, host: &dyn ActionHost, object: u32) -> i32 {
    kind(world, host, object, Which::Primary)
}

/// `GetSecondaryActionKind` (0x0070CC50, ID 16226): the kind Shift's click carries out.
///
/// A creature: a member of the party -1; a corpse 8 where it has a body bag (lootable or not), else 0; then as the primary.
/// A placeable: active and with an Action1 not 0 gives 8, or 4 (an attack) when that action is 4, Destroy.
pub fn secondary_kind(world: &World, host: &dyn ActionHost, object: u32) -> i32 {
    kind(world, host, object, Which::Secondary)
}

fn kind(world: &World, host: &dyn ActionHost, object: u32, which: Which) -> i32 {
    let Some(o) = world.get(object) else {
        return KIND_NONE;
    };
    match o.kind {
        ObjectType::Creature => creature_kind(world, host, object, which),
        ObjectType::Item => KIND_ITEM,
        ObjectType::Placeable if interactive(o) => {
            let action = |n| crate::world::objects::placeables::placeable_action(world, host.data(), object, n);
            match which {
                Which::Primary if action(0) != 0 || action(1) != 0 => KIND_USE,
                Which::Secondary => match action(1) {
                    0 => KIND_NONE,
                    // Destroy: the secondary click on a destructible placeable attacks it.
                    4 => KIND_ATTACK,
                    _ => KIND_USE,
                },
                Which::Primary => KIND_NONE,
            }
        }
        _ => KIND_NONE,
    }
}

fn creature_kind(world: &World, host: &dyn ActionHost, creature: u32, which: Which) -> i32 {
    let controlled = crate::party::controlled(world);
    if creature == controlled {
        return KIND_NONE;
    }
    if crate::party::members_in_order(world).contains(&creature) {
        return match which {
            Which::Secondary => KIND_INVALID,
            // A member talks only while the controlled creature's combat word is 0: the click swaps control to it.
            Which::Primary => match world.get(controlled) {
                Some(c) if c.state.get("combat_state").copied().unwrap_or(0) == 0 => KIND_TALK,
                _ => KIND_INVALID,
            },
        };
    }
    if world.creature_dead(creature) {
        let bag = match which {
            Which::Primary => lootable_bag(world, host, creature),
            Which::Secondary => body_bag(world, creature),
        };
        return if bag.is_some() { KIND_USE } else { KIND_NONE };
    }
    if crate::combat::hostile_to(world, controlled, creature) {
        KIND_ATTACK
    } else if host.has_conversation(creature) && world.interface.game_mode != super::GameMode::Combat {
        KIND_TALK
    } else {
        KIND_NONE
    }
}

/// `PerformActionOnTarget` (0x00712830, ID 16313): `kind` carried out on `target` by the selected members whose effects do not
/// bar orders (`CCParty::GetSelectionFiltered(0x80)`). `secondary` is the call's third argument: which of the placeable's two
/// actions a use takes.
///
/// - 3: the first member talks to it (`Orders::Talk` 0x007F64C0, [`talk_order`]); nothing with no member.
/// - 4: every member is ordered to attack it (`Orders::Attack`, which clears what it was doing), and its attack target (the
///   combat data's +4) becomes it at once.
/// - 5, 6: the target is selected alone, or taken out of the selection.
/// - 8: a corpse is swapped for its body bag (+0x790, when that is a placeable still there); then, with a member and an action
///   of the target's (slot 0x100) that is not 0, the first member is ordered to use it (`Orders::UseObject`) with that action.
/// - any other kind: nothing.
pub fn perform_action_on_target(world: &mut World, host: &dyn ActionHost, target: u32, kind: i32, secondary: bool) {
    let members = crate::selection_filtered(world, host.data(), BARS_ORDERS);
    match kind {
        KIND_TALK => {
            if let Some(&speaker) = members.first() {
                talk_order(world, speaker, target);
            }
        }
        KIND_ATTACK => {
            for member in members {
                attack_order(world, member, target);
            }
        }
        KIND_SELECT => {
            crate::party::select(world, target, false);
        }
        KIND_DESELECT => crate::party::deselect(world, target),
        KIND_USE => {
            let mut used = target;
            if world.get(target).is_some_and(|o| o.kind == ObjectType::Creature)
                && world.creature_dead(target)
                && let Some(bag) = body_bag(world, target)
                && world.get(bag).is_some_and(|b| b.kind == ObjectType::Placeable)
            {
                used = bag;
            }
            let action =
                crate::world::objects::placeables::placeable_action(world, host.data(), used, usize::from(secondary));
            if let Some(&user) = members.first()
                && action != 0
            {
                use_order(world, used, user, action);
            }
        }
        _ => {}
    }
}

/// `PerformPrimaryActionOnTargetUnderCursor` (0x007132B0): the primary kind of the cursor's object, carried out.
pub fn perform_primary_action(world: &mut World, host: &dyn ActionHost, target: u32) {
    let kind = primary_kind(world, host, target);
    perform_action_on_target(world, host, target, kind, false);
}

/// `PerformSecondaryActionOnTargetUnderCursor` (0x00713300) and `PerformSecondaryActionOnTarget` (0x00713390): the secondary
/// kind of the object, carried out with the secondary action of a placeable.
pub fn perform_secondary_action(world: &mut World, host: &dyn ActionHost, target: u32) {
    let kind = secondary_kind(world, host, target);
    perform_action_on_target(world, host, target, kind, true);
}

/// `PerformUseObjectMessage` (0x0070BC60): `Orders::UseObject(user, object, action)` with the message's three fields, whatever
/// the object or the action (the loot panel's Close sends action 2).
pub fn perform_use_object(world: &mut World, user: u32, object: u32, action: i32) {
    use_order(world, object, user, action);
}

/// `Orders::Attack` as a click gives it: the member's work cleared, an ATTACK command of the player's added, and the combat
/// data's attack target (+4) written at once (`PerformActionOnTarget` case 4 writes it after the order, 0x00712A60).
pub(crate) fn attack_order(world: &mut World, member: u32, target: u32) {
    if world.creature_dead(member) {
        return;
    }
    world.clear_all_commands(member);
    let mut order = CommandData {
        kind: ATTACK,
        ints: vec![0],
        objects: vec![target],
        ..CommandData::default()
    };
    order.set_flag(FLAG_PLAYER, true);
    world.add_command(member, order);
    if let Some(m) = world.get_mut(member).filter(|m| m.kind == ObjectType::Creature) {
        m.creature.attack_target = Some(target);
    }
}

/// The primary click's talk (`Orders::Talk` 0x007F64C0, ID 21387, read 2026-10-23): the speaker, where it and the target are not
/// hostile (`IsObjectHostile` 0x0064B900), is given `CommandStartConversation` (0x0069EE80, ID 14349: type 18, object 0 the
/// target, string 0 the name at 0x00C2BE00, taken as empty, so the target's own conversation) at the back of its queue, after the
/// add behaviour's clear: the override -1 makes `CCObject::QueueCommand` (0x0073CD10) take commands.gda's (table 94)
/// `AddBehavior` (`AddBehaviorSelf` behind one of its own kind), 2 for row 18 "Initiate Dialog" in both, so
/// `ClearAllCommands(1)` first: a second click does not queue a second conversation. The target's AI level raised to 1 where
/// it is 0 is the AI master's, not kept.
fn talk_order(world: &mut World, speaker: u32, target: u32) {
    if crate::combat::hostile_to(world, speaker, target) {
        return;
    }
    let mut order = CommandData {
        kind: START_CONVERSATION,
        objects: vec![target],
        strings: vec![String::new()],
        ..CommandData::default()
    };
    order.set_flag(FLAG_PLAYER, true);
    world.clear_all_commands(speaker);
    world.add_command(speaker, order);
}

/// `GameModeExplore::GetHostileTargetOfCreature` (0x0070F2F0, ID 16281): the hostile creature `creature` is going for, none for a
/// dead one. Its queued commands are looked through newest first, then the command under way: the first ATTACK (1) or
/// USE_ABILITY (25) whose object 0 is a creature flagged hostile (+0x4E8, here hostile to the controlled creature) is the answer.
pub fn hostile_target_of_creature(world: &World, creature: u32) -> Option<u32> {
    if world.creature_dead(creature) {
        return None;
    }
    let o = world.get(creature)?;
    let controlled = crate::party::controlled(world);
    let hostile_object = |c: &CommandData| {
        if !matches!(c.kind, ATTACK | crate::commands::USE_ABILITY) {
            return None;
        }
        let id = c.objects.first().copied()?;
        let target = world.get(id).filter(|t| t.kind == ObjectType::Creature)?;
        crate::combat::hostile_to(world, controlled, target.id).then_some(id)
    };
    o.commands
        .iter()
        .rev()
        .find_map(hostile_object)
        .or_else(|| o.current.as_ref().and_then(hostile_object))
}

/// `SelectHostileUnderCursorMessage` (0x00712DE0, ID 16282's neighbour): the select button's release over a hostile. For each
/// selected member whose orders are not barred, in turn: where the controlled creature (not the member, the exe asks for its
/// id each time) is going for a hostile one ([`hostile_target_of_creature`], 0x00710B60), the primary action under the cursor is
/// performed again (the message `PerformPrimaryActionOnTargetUnderCursor` to the mode: every selected member attacks); then the
/// member's attack target is the cursor's object.
pub fn select_hostile_under_cursor(world: &mut World, host: &dyn ActionHost, cursor_object: u32) {
    for member in crate::selection_filtered(world, host.data(), BARS_ORDERS) {
        let controlled = crate::party::controlled(world);
        if hostile_target_of_creature(world, controlled).is_some() {
            perform_primary_action(world, host, cursor_object);
        }
        if let Some(m) = world.get_mut(member).filter(|m| m.kind == ObjectType::Creature) {
            m.creature.attack_target = Some(cursor_object);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        talkers: Vec<u32>,
    }

    impl ActionHost for Host {
        fn data(&self) -> Option<&dyn Data> {
            None
        }
        fn has_conversation(&self, creature: u32) -> bool {
            self.talkers.contains(&creature)
        }
    }

    fn host() -> Host {
        Host { talkers: Vec::new() }
    }

    /// A world with a hero in the party, selected and controlled.
    fn party_of_one() -> (World, u32) {
        let mut w = World::default();
        let area = w.module();
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, [0.0; 3]);
        crate::party::set_follower_state(&mut w, hero, 1);
        crate::set_selection_list(&mut w, &[hero], true);
        (w, hero)
    }

    fn creature(w: &mut World, tag: &str, group: i32) -> u32 {
        let area = w.module();
        let c = w.add(ObjectType::Creature, tag, tag, area, [5.0, 0.0, 0.0]);
        w.get_mut(c).unwrap().state.insert("group", group);
        c
    }

    /// A click on an enemy attacks, on one who talks talks, on the controlled creature itself does nothing (0x0070CAD0).
    #[test]
    fn the_primary_click_attacks_a_hostile_and_talks_to_a_speaker() {
        let (mut w, hero) = party_of_one();
        let hero_group = w.get(hero).unwrap().state.get("group").copied().unwrap_or(-1);
        let foe = creature(&mut w, "foe", hero_group + 1);
        w.set_hostile(hero_group, hero_group + 1, true);
        let friend = creature(&mut w, "friend", hero_group);
        let host = Host { talkers: vec![friend] };
        assert_eq!(primary_kind(&w, &host, foe), KIND_ATTACK);
        assert_eq!(primary_kind(&w, &host, friend), KIND_TALK);
        assert_eq!(primary_kind(&w, &host, hero), KIND_NONE);
        // Nobody to talk to in a fight.
        w.interface.game_mode = super::super::GameMode::Combat;
        assert_eq!(primary_kind(&w, &host, friend), KIND_NONE);
    }

    /// A member of the party is never a target of the secondary action, and the primary one is a talk (a swap of control)
    /// only while the controlled creature is out of combat (0x0070CAD0, 0x0070CC50).
    #[test]
    fn a_party_member_is_swapped_to_only_out_of_combat() {
        let (mut w, hero) = party_of_one();
        let member = creature(&mut w, "member", 0);
        crate::party::set_follower_state(&mut w, member, 1);
        let h = host();
        assert_eq!(primary_kind(&w, &h, member), KIND_TALK);
        assert_eq!(secondary_kind(&w, &h, member), KIND_INVALID);
        w.get_mut(hero).unwrap().state.insert("combat_state", 1);
        assert_eq!(primary_kind(&w, &h, member), KIND_INVALID);
    }

    /// An attack order reaches every selected member, clears what each was doing, and marks the target at once.
    #[test]
    fn an_attack_is_ordered_of_every_selected_member() {
        let (mut w, hero) = party_of_one();
        let second = creature(&mut w, "second", 0);
        crate::party::set_follower_state(&mut w, second, 1);
        crate::set_selection_list(&mut w, &[hero, second], true);
        let foe = creature(&mut w, "foe", 5);
        perform_action_on_target(&mut w, &host(), foe, KIND_ATTACK, false);
        for m in [hero, second] {
            let o = w.get(m).unwrap();
            assert_eq!(
                o.commands.back().map(|c| (c.kind, c.objects.clone())),
                Some((ATTACK, vec![foe]))
            );
            assert_eq!(o.creature.attack_target, Some(foe));
        }
    }

    /// A talk is the first selected member's alone, and a second click does not queue a second conversation.
    #[test]
    fn a_talk_is_one_conversation_of_the_first_member() {
        let (mut w, hero) = party_of_one();
        let second = creature(&mut w, "second", 0);
        crate::party::set_follower_state(&mut w, second, 1);
        crate::set_selection_list(&mut w, &[hero, second], true);
        let npc = creature(&mut w, "npc", 0);
        for _ in 0..2 {
            perform_action_on_target(&mut w, &host(), npc, KIND_TALK, false);
        }
        assert_eq!(w.get(hero).unwrap().commands.len(), 1);
        assert!(w.get(second).unwrap().commands.is_empty());
    }

    /// The select and deselect kinds work the party's selection.
    #[test]
    fn select_and_deselect_move_the_selection() {
        let (mut w, hero) = party_of_one();
        let second = creature(&mut w, "second", 0);
        crate::party::set_follower_state(&mut w, second, 1);
        perform_action_on_target(&mut w, &host(), second, KIND_SELECT, false);
        assert_eq!(crate::party::selection(&w), vec![second]);
        crate::set_selection_list(&mut w, &[hero, second], true);
        perform_action_on_target(&mut w, &host(), second, KIND_DESELECT, false);
        assert_eq!(crate::party::selection(&w), vec![hero]);
    }

    /// A creature is going for a hostile one by its queue (newest first) or the command under way; a dead one for none
    /// (0x0070F2F0).
    #[test]
    fn a_creatures_hostile_target_is_found_in_its_commands() {
        let (mut w, hero) = party_of_one();
        let hero_group = w.get(hero).unwrap().state.get("group").copied().unwrap_or(-1);
        let foe = creature(&mut w, "foe", hero_group + 1);
        w.set_hostile(hero_group, hero_group + 1, true);
        let friend = creature(&mut w, "friend", hero_group);
        assert_eq!(hostile_target_of_creature(&w, hero), None);
        let attack = |target| CommandData {
            kind: ATTACK,
            objects: vec![target],
            ..CommandData::default()
        };
        // Attacking a friend is not going for a hostile one.
        w.get_mut(hero).unwrap().commands.push_back(attack(friend));
        assert_eq!(hostile_target_of_creature(&w, hero), None);
        w.get_mut(hero).unwrap().commands.push_back(attack(foe));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(foe));
        w.get_mut(hero).unwrap().commands.clear();
        w.get_mut(hero).unwrap().current = Some(attack(foe));
        assert_eq!(hostile_target_of_creature(&w, hero), Some(foe));
    }

    /// A click on a hostile marks it as the attack target of every selected member, and orders the attack again only where the
    /// controlled creature is already going for a hostile one (0x00712DE0).
    #[test]
    fn selecting_a_hostile_marks_it_and_attacks_only_when_already_fighting() {
        let (mut w, hero) = party_of_one();
        let hero_group = w.get(hero).unwrap().state.get("group").copied().unwrap_or(-1);
        let foe = creature(&mut w, "foe", hero_group + 1);
        let other = creature(&mut w, "other", hero_group + 1);
        w.set_hostile(hero_group, hero_group + 1, true);
        select_hostile_under_cursor(&mut w, &host(), foe);
        assert_eq!(w.get(hero).unwrap().creature.attack_target, Some(foe));
        assert!(w.get(hero).unwrap().commands.is_empty());
        w.get_mut(hero).unwrap().current = Some(CommandData {
            kind: ATTACK,
            objects: vec![other],
            ..CommandData::default()
        });
        select_hostile_under_cursor(&mut w, &host(), foe);
        assert_eq!(
            w.get(hero).unwrap().commands.back().map(|c| c.objects.clone()),
            Some(vec![foe])
        );
    }

    /// A use by message is an order as sent: any action, no kind.
    #[test]
    fn a_use_by_message_is_the_order_as_sent() {
        let (mut w, hero) = party_of_one();
        let area = w.module();
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, [1.0, 0.0, 0.0]);
        perform_use_object(&mut w, hero, chest, 2);
        let c = w.get(hero).unwrap().commands.back().cloned().unwrap();
        assert_eq!(
            (c.kind, c.ints, c.objects),
            (crate::commands::USE_OBJECT, vec![2], vec![chest])
        );
    }
}
