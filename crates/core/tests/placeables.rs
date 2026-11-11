//! A placeable's contracts as the pointer meets them (`CCCreature::CanPerformPlaceableAction` 0x006A8860).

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
