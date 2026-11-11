//! The stealth and ghost treatments of a creature's hand items (#353): a visual effect put on each item in the main hand, the
//! off hand and the ranged slot, which the host draws on the wielded model (vfx start.rs).
//!
//! - **Stealth** (`CCCreature::ApplyHandItemStealth` 0x006BC360): the item's stealth effects and property visual are taken off,
//!   then a type-4 visual effect of duration type 4 is added to the item: row `s_stealthCrustVfxId` (0x00C021BC, 90284, `fxa_stealth_c`,
//!   the crust `skill_stealth.nss` puts on the creature), ability 0x186EB (100075, the stealth skill), the item its own creator.
//!   `RemoveItemStealthEffect` (0x006BC290) removes the effects of duration type 4 and that ability, the protected ones too.
//!   Only a creature of the party gets it (the byte at +0x4F8, `IsInParty`): `RefreshHandItemStealth` (0x006BC420, run by the
//!   creature's update while its dirty flag +0x7F8 is set, which `SetStealthEnabled` 0x006A2400 sets on a change) applies it to each hand item
//!   when stealth is on, clears it when off (`ClearHandItemStealth` 0x006BC340), and for a creature outside the party only
//!   clears the flag after `ApplyShownInRoomFlag`; a weapon equipped later gets it at `OnItemEquipped` (0x006C16E0, at 0x006C1881).
//! - **Ghost** (`CCCreature::SetGhost` 0x006BBFC0): on a change of the flag (+0xC90) `ForEachHandSlotItem` (0x006A0ED0) applies
//!   `ApplyGhostVfxToItem` (0x006A6690: row 3007, ability 150004, duration type 4) or `RemoveItemGhostEffect` (0x006BBF10: duration type
//!   4 and that ability); an item equipped later gets it too (0x006C1889).
//!
//! The item's property visual is taken off by the stealth (`CCItem::RemovePropertyVfx` 0x007579F0, `ApplyHandItemStealth`) and put back
//! when it is cleared (`ApplyLastOnHitPropertyVfx` 0x00759880, `ClearHandItemStealth`): effects/property_vfx.rs.
//!

use super::manager::{EffectFilter, Test};
use super::{DURATION_EQUIPPED, TYPE_VISUAL_EFFECT};
use crate::vm::functions::Functions;

/// The visual rows: `s_stealthCrustVfxId` (0x00C021BC) and `GHOST_VFX`.
pub const STEALTH_VFX: i32 = 90284;
pub const GHOST_VFX: i32 = 3007;
/// The abilities that mark them: the stealth skill's (0x186EB) and `ABILITY_TRAIT_GHOST` (0x249F4).
pub const STEALTH_ABILITY: i32 = 100075;
pub const GHOST_ABILITY: i32 = 150004;

/// The slots `ForEachHandSlotItem` walks (0x00B0F3BC): main hand, off hand, ranged ammunition.
const HAND_SLOTS: [i32; 3] = [0, 1, 2];

impl Functions<'_> {
    /// The items in a creature's hand slots (the active weapon set's), in the order `ForEachHandSlotItem` visits them.
    fn hand_items(&self, creature: u32) -> Vec<u32> {
        let Some(o) = self.world.get(creature) else {
            return Vec::new();
        };
        HAND_SLOTS.iter().filter_map(|s| o.equipped.get(s).copied()).collect()
    }

    /// A type-4 visual effect of duration type 4 on an item, the item its creator (`CGameEffect` made by hand, then
    /// `SEffectsHolder::AddEffect`).
    fn add_hand_item_effect(&mut self, item: u32, row: i32, ability: i32) {
        let mut e = self.new_effect(TYPE_VISUAL_EFFECT, item);
        e.duration_type = DURATION_EQUIPPED;
        e.ability = ability;
        e.ints = vec![row];
        self.hold_effect(item, e);
    }

    /// The effects of duration type 4 and an ability taken off an item, protected ones too (`RemoveItemStealthEffect`,
    /// `RemoveItemGhostEffect`: `RemoveMatchingEffects(.., true)`).
    fn remove_hand_item_effect(&mut self, item: u32, ability: i32) {
        let pick = move |e: &super::EffectData| e.ability == ability;
        let filter = EffectFilter::default()
            .require(Test::DurationType(DURATION_EQUIPPED))
            .require(Test::When(&pick));
        self.remove_matching_effects(item, filter, true);
    }

    /// `ApplyHandItemStealth` (0x006BC360).
    pub(crate) fn apply_hand_item_stealth(&mut self, item: u32) {
        self.remove_hand_item_effect(item, STEALTH_ABILITY);
        self.remove_property_vfx(item, item);
        self.add_hand_item_effect(item, STEALTH_VFX, STEALTH_ABILITY);
    }

    /// `ApplyGhostVfxToItem` (0x006A6690): added whatever the item has.
    pub(crate) fn apply_ghost_vfx_to_item(&mut self, item: u32) {
        self.add_hand_item_effect(item, GHOST_VFX, GHOST_ABILITY);
    }

    /// What `OnItemEquipped` (0x006C16E0) does for an item put in a hand slot: the stealth of a party creature that is
    /// stealthed (0x006C1881), then the ghost's (0x006C1889).
    pub(crate) fn hand_item_equipped(&mut self, creature: u32, item: u32) {
        let flag = |w: &crate::world::World, key| {
            w.get(creature)
                .and_then(|o| o.state.get(key).copied())
                .is_some_and(|v| v != 0)
        };
        if crate::party::in_party(self.world, creature) && flag(self.world, "stealth") {
            self.apply_hand_item_stealth(item);
        }
        if flag(self.world, "ghost") {
            self.apply_ghost_vfx_to_item(item);
        }
    }

    /// `SetGhost` (0x006BBFC0) on a change of the flag: the hand items' ghost effect applied or removed. (The pathfinder's
    /// ghost flag and obstacle, `LiftObstacle` and `PlaceObstacle`, are the walk grid's, which reads the state.)
    pub(crate) fn ghost_changed(&mut self, creature: u32, ghost: bool) {
        for item in self.hand_items(creature) {
            if ghost {
                self.apply_ghost_vfx_to_item(item);
            } else {
                self.remove_hand_item_effect(item, GHOST_ABILITY);
            }
        }
    }
}

/// `CCCreature::SetStealthEnabled` (0x006A2400) on a change of the stored int: it only sets the creature's dirty byte (+0x7F8);
/// the hand items follow at the creature's next client update ([`refresh_hand_item_stealth`]).
pub(crate) fn set_stealth_enabled(world: &mut crate::world::World, creature: u32) {
    if let Some(o) = world.get_mut(creature) {
        o.creature.timers.stealth_dirty = true;
    }
}

/// `CCCreature::RefreshHandItemStealth` (0x006BC420), run by the client update each frame (the CALL at 0x006BD6E3): nothing
/// unless the dirty byte (+0x7F8, 0x006BC42A) is set. Then the in-party byte read now (+0x4F8, 0x006BC439) picks: in the
/// party, the hand items get the stealth effect while the stealth int (+0x7F0) is nonzero (`ApplyHandItemStealth`, 0x006BC446)
/// and lose it when it is zero (`ClearHandItemStealth`, 0x006BC459), and the byte is cleared. Outside the party the exe applies
/// the shown-in-room flag to the creature's effect visuals (`ApplyShownInRoomFlag`, 0x006BC495), which Paragon's visuals read
/// from the creature itself ([`crate::world::creature::set_shown_in_room`]), and clears the byte only when the chain
/// 0x006BC46C to 0x006BC491 reaches a model with a physics object: the animation base (slot 0x60 of the sub-object at +0x70 is
/// `CCObject::GetAnimation` 0x0069A000, the field +0x154 `CreateAnimBase` 0x00694DB0 makes with `AnimBase::Create` 0x00A61770),
/// its `AnimModelLods` (+0x18, `AnimBase::AnimBase` 0x00A60B50), that holder's current model (+4, `AnimModelLods::ActivatePendingModel`
/// 0x00A68910 moves the pending one there), minus 8 for the graphics `Object` (0x006BC485), whose +0x1BC is its physics object
/// (`Object::SetPhysicsObject` 0x00542720, from `Object::TakeOverFrom` 0x0054E201 when a model takes over another's; cleared by
/// `DetachPhysicsObject` 0x00542770; the object the coarse selection actor lives in, `CCCreature::CreateCoarseSelectionActor`
/// 0x006A1730). No such model: the byte stays set and the next update tries again. The model and its physics object are the
/// host's, which core does not hold, so core clears the byte for every creature outside the party.
// INFERRED: the host's model of a creature outside the party always has its physics object by the time of the update; the exe's
// byte stays set (and ApplyShownInRoomFlag runs again each update, harmlessly) while the model is missing or has none.
pub(crate) fn refresh_hand_item_stealth(f: &mut Functions<'_>, creature: u32) {
    let Some(o) = f.world.get(creature) else { return };
    if !o.creature.timers.stealth_dirty {
        return;
    }
    let stealth = o.state.get("stealth").copied().unwrap_or(0) != 0;
    if crate::party::in_party(f.world, creature) {
        for item in f.hand_items(creature) {
            if stealth {
                f.apply_hand_item_stealth(item);
            } else {
                // `ClearHandItemStealth` (0x006BC340): the stealth effect off, the property visual back.
                f.remove_hand_item_effect(item, STEALTH_ABILITY);
                f.apply_last_on_hit_property_vfx(item, item);
            }
        }
    }
    if let Some(o) = f.world.get_mut(creature) {
        o.creature.timers.stealth_dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{ObjectType, World};

    fn setup() -> (World, u32, u32) {
        let mut w = World::default();
        let creature = w.hero();
        let area = w.get(creature).unwrap().area;
        let item = w.add(ObjectType::Item, "i", "i", area, [0.0; 3]);
        w.get_mut(creature).unwrap().equipped.insert(0, item);
        (w, creature, item)
    }

    fn marks(w: &World, item: u32) -> Vec<i32> {
        w.get(item).unwrap().effects.iter().map(|e| e.ability).collect()
    }

    /// A ghost's hand items carry the ghost visual while it is a ghost and lose it when it is not (SetGhost 0x006BBFC0).
    #[test]
    fn a_ghosts_hand_items_wear_the_ghost_effect_until_it_stops_being_one() {
        let (mut w, creature, item) = setup();
        let mut f = Functions::new(&mut w);
        f.ghost_changed(creature, true);
        assert_eq!(marks(f.world, item), vec![GHOST_ABILITY]);
        f.ghost_changed(creature, false);
        assert!(marks(f.world, item).is_empty());
    }

    /// A stealthed party creature's hand items wear the stealth effect once however often it is applied (ApplyHandItemStealth
    /// removes the old first), and lose it with the stealth (0x006BC420, 0x006BC340).
    #[test]
    fn stealth_marks_a_party_creatures_hand_items_once() {
        let (mut w, creature, item) = setup();
        let mut f = Functions::new(&mut w);
        set_stealth_enabled(f.world, creature);
        refresh_hand_item_stealth(&mut f, creature);
        f.apply_hand_item_stealth(item);
        assert_eq!(marks(f.world, item), vec![STEALTH_ABILITY]);
        f.world.get_mut(creature).unwrap().state.insert("stealth", 0);
        set_stealth_enabled(f.world, creature);
        refresh_hand_item_stealth(&mut f, creature);
        assert!(marks(f.world, item).is_empty());
    }
}
