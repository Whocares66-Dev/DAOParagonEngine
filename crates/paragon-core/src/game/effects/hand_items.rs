//! The stealth and ghost treatments of a creature's hand items (#353): a visual effect put on each item in the main
//! hand, the off hand and the ranged slot, which the host draws on the wielded model (vfx start.rs).
//!
//! - **Stealth** (`CCCreature::ApplyHandItemStealth` 0x006BC360): the item's stealth effects and property visual are
//!   taken off, then a type-4 visual effect of duration type 4 is added to the item: row `s_stealthCrustVfxId`
//!   (0x00C021BC, 90284, `fxa_stealth_c`, the crust `skill_stealth.nss` puts on the creature), ability 0x186EB (100075,
//!   the stealth skill), the item its own creator. `RemoveItemStealthEffect` (0x006BC290) removes the effects of
//!   duration type 4 and that ability, the protected ones too. Only a creature of the party gets it (the byte at
//!   +0x4F8, `IsInParty`): `RefreshHandItemStealth` (0x006BC420, run by the creature's update while its dirty flag
//!   +0x7F8 is set, which `SetStealthEnabled` 0x006A2400 sets on a change) applies it to each hand item when stealth is
//!   on, clears it when off (`ClearHandItemStealth` 0x006BC340), and for a creature outside the party only clears the
//!   flag after `ApplyShownInRoomFlag`; a weapon equipped later gets it at `OnItemEquipped` (0x006C16E0, at
//!   0x006C1881).
//! - **Ghost** (`CCCreature::SetGhost` 0x006BBFC0): on a change of the flag (+0xC90) `ForEachHandSlotItem` (0x006A0ED0)
//!   applies `ApplyGhostVfxToItem` (0x006A6690: row 3007, ability 150004, duration type 4) or `RemoveItemGhostEffect`
//!   (0x006BBF10: duration type 4 and that ability); an item equipped later gets it too (0x006C1889).
//!
//! The item's property visual is taken off by the stealth (`CCItem::RemovePropertyVfx` 0x007579F0,
//! `ApplyHandItemStealth`) and put back when it is cleared (`ApplyLastOnHitPropertyVfx` 0x00759880,
//! `ClearHandItemStealth`): effects/property_vfx.rs.
//!

use super::{DURATION_EQUIPPED, TYPE_VISUAL_EFFECT};
use crate::game::Game;
use crate::game::effects::life::Notify;
use crate::world::World;

/// The visual rows: `s_stealthCrustVfxId` (0x00C021BC) and `GHOST_VFX`.
pub const STEALTH_VFX: i32 = 90284;
pub const GHOST_VFX: i32 = 3007;
/// The abilities that mark them: the stealth skill's (0x186EB) and `ABILITY_TRAIT_GHOST` (0x249F4).
pub const STEALTH_ABILITY: i32 = 100075;
pub const GHOST_ABILITY: i32 = 150004;

/// The slots `ForEachHandSlotItem` walks (0x00B0F3BC): main hand, off hand, ranged ammunition.
const HAND_SLOTS: [i32; 3] = [0, 1, 2];

/// The items in a creature's hand slots (the active weapon set's), in the order `ForEachHandSlotItem` visits them.
fn hand_items(world: &World, creature: u32) -> Vec<u32> {
    let Some(o) = world.holdings(creature) else {
        return Vec::new();
    };
    HAND_SLOTS.iter().filter_map(|s| o.equipped.get(s).copied()).collect()
}

/// A type-4 visual effect of duration type 4 on an item, the item its creator (`CGameEffect` made by hand, then
/// `SEffectsHolder::AddEffect`).
fn add_hand_item_effect(game: &mut Game<'_>, item: u32, row: i32, ability: i32) {
    let mut e = super::record::new_effect(game.world, game.tables, TYPE_VISUAL_EFFECT, item);
    e.duration_type = DURATION_EQUIPPED;
    e.ability = ability;
    e.script.set(super::visuals::VFX_ROW, row);
    super::life::hold_effect(game, item, e);
}

/// The effects of duration type 4 and an ability taken off an item, protected ones too (`RemoveItemStealthEffect`,
/// `RemoveItemGhostEffect`: `RemoveMatchingEffects(.., true)`).
fn remove_hand_item_effect(game: &mut Game<'_>, item: u32, ability: i32) {
    let pick = |e: &super::EffectData| e.duration_type == DURATION_EQUIPPED && e.ability == ability;
    super::life::remove_matching_effects(game, item, &pick, true);
}

/// `ApplyHandItemStealth` (0x006BC360).
pub(crate) fn apply_hand_item_stealth(game: &mut Game<'_>, item: u32) {
    remove_hand_item_effect(game, item, STEALTH_ABILITY);
    super::property_vfx::remove_property_vfx(game, item, item);
    add_hand_item_effect(game, item, STEALTH_VFX, STEALTH_ABILITY);
}

/// `ApplyGhostVfxToItem` (0x006A6690): added whatever the item has.
pub(crate) fn apply_ghost_vfx_to_item(game: &mut Game<'_>, item: u32) {
    add_hand_item_effect(game, item, GHOST_VFX, GHOST_ABILITY);
}

/// What `OnItemEquipped` (0x006C16E0) does for an item put in a hand slot: the stealth of a party creature that is
/// stealthed (0x006C1881), then the ghost's (0x006C1889).
pub(crate) fn hand_item_equipped(game: &mut Game<'_>, creature: u32, item: u32) {
    let stealthed = |w: &World| w.creature(creature).is_some_and(|o| o.concealment.stealthed());
    let ghost = |w: &World| w.creature(creature).is_some_and(|o| o.controller.is_ghost());
    if crate::game::party::membership::in_party(game.world, creature) && stealthed(game.world) {
        apply_hand_item_stealth(game, item);
    }
    if ghost(game.world) {
        apply_ghost_vfx_to_item(game, item);
    }
}

/// `CCCreature::SetGhost` (0x006BBFC0): on a change of the stored int, the hand items' ghost effect applied (not 0) or
/// removed (0); the int stored; then, by the creature's state after it, a creature now a ghost loses its physics
/// controller (which [`crate::world::placement::has_controller`] answers from the int), and one no longer a ghost
/// that had none has it made ([`crate::world::World::create_physics_controller`], 0x006B1ED0: with its forced snap, so
/// a creature un-ghosted inside a wall or another creature is moved to the nearest safe place). Nothing for an id
/// that names no creature.
///
/// Lift on a change (0x006BBFEE), then place after the controller settles even if the flag stayed
/// the same (0x006BC010, 0x006BC03B).
pub(crate) fn set_ghost(game: &mut Game<'_>, creature: u32, ghost: i32) {
    use crate::ai::movement::creature_stamps;
    let Some(was) = game.world.creature(creature).map(|c| c.controller.ghost) else {
        return;
    };
    if was != ghost {
        for item in hand_items(game.world, creature) {
            if ghost != 0 {
                apply_ghost_vfx_to_item(game, item);
            } else {
                remove_hand_item_effect(game, item, GHOST_ABILITY);
            }
        }
        creature_stamps::lift_obstacle(game.world, creature);
    }
    let had = crate::world::placement::has_controller(game.world, game.tables, creature);
    if let Some(c) = game.world.creature_mut(creature) {
        c.controller.ghost = ghost;
    }
    if had && ghost != 0 {
        game.world.destroy_physics_controller(creature);
    } else if !had && ghost == 0 {
        game.world.create_physics_controller(game.tables, creature);
    }
    creature_stamps::place_current_obstacle(game.world, game.tables, creature, None);
}

/// What `CCCreature::ReapplyGoreThreshold` (0x006B19B0) does to the hand items' effects around the weapon models'
/// rebuild: before it, each hand item's holder slot 0x18 (`ForEachHandSlotItem` 0x006A0ED0, CALL at 0x006B1A07, with
/// `CCItem::CallVisualSlot6`, `SEffectsHolder::RemoveAllEffects` 0x007A1710: the remove handlers run, the effects kept;
/// the visuals stop); after it, and only for an active creature (its byte +0x2C5, tested at 0x006B1B92), slot 0x14 with
/// 0 (`CallVisualSlot5Null`, the events off: [`apply_all_effects`](crate::game::effects::suspend::apply_all_effects)).
/// The model's own part (its flag 2, the weapons' meshes) is the host's.
pub(crate) fn reapply_hand_item_effects(game: &mut Game<'_>, creature: u32) {
    let items = hand_items(game.world, creature);
    for &item in &items {
        super::suspend::remove_all_effects_keep(game, item);
    }
    if game.world.activity(creature).is_some_and(|o| o.active) {
        for item in items {
            super::suspend::apply_all_effects(game, item, Notify::Quiet);
        }
    }
}

/// What `CCCreature::BuildModel` (0x006BDC70) does for effects once the model is built, in any game mode but loading
/// (the mode's number 9 is the loading mode, `GM_LOADING`; 0x006BE09F compares it): the creature's own effects applied
/// again (holder slot 0x14 with 0, the CALL at 0x006BE0AF) and those of each item in its equipment (the CALL at
/// 0x006BE0F0), the events off. The equipment location's count (`Equipment::GetItemCount`,
/// `ItemLocation::GetItemCount`) is that of the active set's slots, which `equipped` holds. A load reaches the effects
/// when the object is shown ([`crate::world::objects::scene::set_visible`]).
pub(crate) fn build_model_effects(game: &mut Game<'_>, creature: u32) {
    if game.world.game_mode_controller().mode() == crate::gui::GameMode::Loading {
        return;
    }
    super::suspend::apply_all_effects(game, creature, Notify::Quiet);
    super::suspend::set_equipped_items_effects_active(game, creature, true);
}

/// `CCCreature::SetStealthEnabled` (0x006A2400): nothing for the int it already holds, unless the game mode is loading
/// (0x006A244C); otherwise the int stored (+0x7F0), the creature's dirty byte set (+0x7F8) so the hand items follow
/// at its next client update ([`refresh_hand_item_stealth`]), and when turning stealth on (`enabled != 0`) the update
/// throttle forced to wake immediately (`+0xB9C = -1`, [`crate::game::creature_throttle::store`]). Its callers: the
/// script's SetStealthEnabled. Not ported: the four swing sounds' volume (the stealth volume while on, 0 dB off) and
/// the online telemetry.
pub(crate) fn set_stealth_enabled(world: &mut World, creature: u32, enabled: i32) {
    let loading = world.game_mode_controller().mode() == crate::gui::GameMode::Loading;
    let Some(o) = world.creature_mut(creature) else {
        return;
    };
    if o.concealment.stealth_mode == enabled && !loading {
        return;
    }
    o.concealment.stealth_mode = enabled;
    o.timers.stealth_dirty = true;
    if enabled != 0 {
        crate::game::creature_throttle::store(world, creature, true);
    }
}

/// `CCCreature::RefreshHandItemStealth` (0x006BC420), run by the client update each frame (the CALL at 0x006BD6E3):
/// nothing unless the dirty byte (+0x7F8, 0x006BC42A) is set. Then the in-party byte read now (+0x4F8, 0x006BC439)
/// picks: in the party, the hand items get the stealth effect while the stealth int (+0x7F0) is nonzero
/// (`ApplyHandItemStealth`, 0x006BC446) and lose it when it is zero (`ClearHandItemStealth`, 0x006BC459), and the byte
/// is cleared. Outside the party the exe applies the shown-in-room flag to the creature's effect visuals
/// (`ApplyShownInRoomFlag`, 0x006BC495), which Paragon's visuals read from the creature itself
/// ([`crate::world::creature::room_visibility::set_shown_in_room`]), and clears the byte only when the chain 0x006BC46C
/// to 0x006BC491 reaches a model with a physics object: the animation base (slot 0x60 of the sub-object at +0x70
/// returns the field +0x154, which `CreateAnimBase` 0x00694DB0 fills), its model holder (+0x18, `AnimModelLods`), the
/// holder's current model (+4), minus 8 for the graphics `Object` (0x006BC485), whose +0x1BC is its physics object
/// (written by `Object::SetPhysicsObject` 0x00542720 when a model takes over another's). No such model: the byte stays
/// set and the next update tries again. The model and its physics object are the host's, which core does not hold, so
/// core clears the byte for every creature outside the party.
// INFERRED: core clears the byte at once for a creature outside the party; the exe requires the creature's model, with
// its physics object (the test at 0x006BC48A), and till then keeps the byte set and runs ApplyShownInRoomFlag again
// each update.
pub(crate) fn refresh_hand_item_stealth(game: &mut Game<'_>, creature: u32) {
    let Some(o) = game.world.creature(creature) else { return };
    if !o.timers.stealth_dirty {
        return;
    }
    let stealth = o.concealment.stealth_mode != 0;
    // the byte: CALL 0x006BC432 (0x00838210)
    let in_party = crate::game::party::membership::in_party(game.world, creature);
    if in_party {
        for item in hand_items(game.world, creature) {
            if stealth {
                apply_hand_item_stealth(game, item); // the callback pushed at 0x006BC446 (0x006BC360)
            } else {
                // `ClearHandItemStealth` (0x006BC340): the stealth effect off (CALL 0x006BC346), the property visual
                // back.
                remove_hand_item_effect(game, item, STEALTH_ABILITY);
                super::property_vfx::apply_last_on_hit_property_vfx(game, item, item); // CALL 0x006BC351 (0x00759880)
            }
        }
    }
    if let Some(o) = game.world.creature_mut(creature) {
        o.timers.stealth_dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::creature_throttle::ThrottleStore;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    #[test]
    fn set_stealth_enabled_wakes_throttle_when_turning_on() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);

        set_stealth_enabled(&mut w, c, 0);
        assert_eq!(w.remove_part::<ThrottleStore>(c), None, "unchanged: no wake");

        set_stealth_enabled(&mut w, c, 1);
        assert_eq!(
            w.remove_part::<ThrottleStore>(c),
            Some(ThrottleStore { wake: true }),
            "turning stealth on wakes the update throttle"
        );

        set_stealth_enabled(&mut w, c, 1);
        assert_eq!(w.remove_part::<ThrottleStore>(c), None, "repeating on: no wake");

        set_stealth_enabled(&mut w, c, 0);
        assert_eq!(w.remove_part::<ThrottleStore>(c), None, "turning stealth off: no wake");
    }
}
