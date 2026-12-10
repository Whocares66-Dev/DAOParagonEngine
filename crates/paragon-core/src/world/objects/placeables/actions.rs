use super::super::placeable::{Placeable, action_unless_plot, placeable_action, state_row};
use super::is_inventory_empty;
use crate::game::Game;
use crate::tables::placeable_interactions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::interact;
use crate::world::state::object::ObjectType;

/// `CCPlaceable::RefreshActionLabels` (0x0074C760): the two texts the pointer shows for the actions its state
/// offers (`GetAction` 0 and 1), kept in the placeable's strings as `action_label` and `action_label_2`. Each is
/// the text of its row of placeable_interactions (table 100): the `StrRef` (the `DisabledStrRef` for the first when
/// `enabled` is clear) when that is set, else "?" and the row's `Label` (`DisabledLabel` likewise); an action of 0
/// leaves its label empty. The second always reads the enabled columns. Nothing happens without the rules.
pub fn refresh_action_labels(game: &mut Game<'_>, o: u32, enabled: bool) {
    refresh_labels(game.world, game.tables, o, enabled);
}

fn refresh_labels(world: &mut World, data: &dyn Data, o: u32, enabled: bool) {
    if !data.has_install() || world.placeable(o).is_none() {
        return;
    }
    let row = state_row(world, data, o, None);
    let standing = world.standing(o);
    let [first, second] = [0, 1].map(|index| action_unless_plot(standing, row.as_ref().map_or(0, |r| r.action(index))));
    let label = |id: i32, strref: fn(&dyn Data, i32) -> i32, name: fn(&dyn Data, i32) -> String| -> String {
        if id == 0 {
            return String::new();
        }
        let reference = strref(data, id);
        if reference != 0 {
            data.string(reference).unwrap_or_default()
        } else {
            let mut text = name(data, id);
            text.insert(0, '?');
            text
        }
    };
    let (s0, l0): (fn(&dyn Data, i32) -> i32, fn(&dyn Data, i32) -> String) = if enabled {
        (placeable_interactions::str_ref, placeable_interactions::label)
    } else {
        (
            placeable_interactions::disabled_str_ref,
            placeable_interactions::disabled_label,
        )
    };
    let texts = (
        label(first, s0, l0),
        label(second, placeable_interactions::str_ref, placeable_interactions::label),
    );
    if let Some(p) = world.placeable_mut(o) {
        p.labels.primary_action.text = Some(texts.0);
        p.labels.secondary_action.text = Some(texts.1);
    }
}

/// HIDDEN_ROGUE, the ability `CCCreature::CanPerformPlaceableAction` (0x006A8860) asks for (0xFB4 = 4020) before a lock
/// may be picked.
const HIDDEN_ROGUE: i32 = 0xFB4;
/// The lock level under which it may be picked (0x006A8860: placeable +0x5E0, signed, below 10000).
const PICK_LOCK_LIMIT: i32 = 10_000;
/// `placeable_interactions`' Unlock row (3), the one primary action 0x006A8860 tests (`CMP AX, 3`).
const ACTION_UNLOCK: i32 = 3;

/// `CCCreature::CanPerformPlaceableAction` (0x006A8860), what the pointer asks of the placeable under it
/// (`GameModeExplore:: GetObjectCursorName` 0x0070CDA0, the controlled `creature`): `action` is the placeable's primary
/// action (`GetAction` 0). Any action but Unlock is enabled; an Unlock is enabled when the placeable needs no key
/// (+0x5E4 clear) and its lock is under 10000 and the creature has HIDDEN_ROGUE, else when the key tagged as the
/// placeable's (+0x574) is in the creature's backpack (`FindByTag` with the tag as it stands, an empty one too,
/// compared with case). It always ends with `RefreshActionLabels(enabled)` (0x006A88E2), so the placeable's two label
/// texts take the disabled variants while it cannot be done.
pub fn can_perform_placeable_action(
    world: &mut World,
    data: &dyn Data,
    creature: u32,
    placeable: u32,
    action: i32,
) -> bool {
    let enabled = placeable_action_enabled(world, creature, placeable, action);
    // Every path ends in `RefreshActionLabels(placeable, enabled)` (0x006A88E2).
    refresh_labels(world, data, placeable, enabled);
    enabled
}

fn placeable_action_enabled(world: &World, creature: u32, placeable: u32, action: i32) -> bool {
    // The primary action is asked of slot 0x100 with 0 (0x006A8875), whatever key is held: the caller (0x0070CDA0) asks
    // this only when the secondary key is up.
    if action != ACTION_UNLOCK {
        return true;
    }
    let (Some(_), Some(c)) = (world.get(placeable), world.abilities(creature)) else {
        return false;
    };
    let p = world.placeable(placeable);
    // The lock's fields; anything not a placeable reads as one made with no key required and an easy lock, as before.
    let open = p.is_none_or(|h| h.lock.key_required == 0 && h.lock.pick_lock < PICK_LOCK_LIMIT);
    if open && c.holds(HIDDEN_ROGUE) {
        return true;
    }
    // `FindByTag` is given the tag as it stands, an empty one too (0x006A88CD): no emptiness filter. Each item's tag
    // (+0xB8) is compared exactly, with case (`std::operator==` 0x004C0DE0 at 0x00761408, a `wstring::compare`).
    let key = p.map_or("", |h| h.lock.key.name.as_str());
    world
        .backpack(creature)
        .iter()
        .any(|i| world.get(*i).is_some_and(|i| i.tag == key))
}

/// `CCPlaceable::IsPickable` (slot 0x190, 0x00750ED0): the interactive byte (+0x42C) with its rooms' state (+0x6E4) in
/// view ([`crate::world::rooms::placeable_room_in_view`]), which the pick asks of a placeable before slot 0x194
/// ([`super::super::placeable::is_usable_now`]). An absent interactive flag reads as interactive.
pub fn is_pickable(placeable: Option<&Placeable>, standing: &crate::world::state::standing::Standing) -> bool {
    interact::interactive(standing) && crate::world::rooms::placeable_room_in_view(placeable)
}

/// Part of `CCPlaceable::ShouldShowInteractiveEffect`: `CCPlaceable::ShouldShowInteractiveEffect` (0x0074E940): an
/// interactive placeable that holds items and whose primary action (`GetAction(0)`, slot 0x100) is 3 or 0xB shows the
/// interactive sparkle (`FinishLoad` 0x007528D0 adds it, or removes the innate effects, by this). Anything else does
/// not.
pub fn placeable_should_show_interactive_effect(world: &World, data: &dyn Data, o: u32) -> bool {
    if world.get(o).is_none_or(|p| p.kind != ObjectType::Placeable) {
        return false;
    }
    world.standing(o).is_some_and(interact::interactive)
        && world.holdings(o).is_some_and(|h| !is_inventory_empty(h))
        && matches!(placeable_action(world, data, o, 0), 3 | 0xB)
}
