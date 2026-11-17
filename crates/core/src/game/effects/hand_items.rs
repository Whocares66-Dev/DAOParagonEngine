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

use super::apply::apply_all_effects;
use super::manager::{EffectFilter, Test};
use super::{DURATION_EQUIPPED, TYPE_VISUAL_EFFECT};
use crate::scripting::commands::Functions;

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
        if crate::game::party::membership::in_party(self.world, creature) && flag(self.world, "stealth") {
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

/// What `CCCreature::ReapplyGoreThreshold` (0x006B19B0) does to the hand items' effects around the weapon models' rebuild: before
/// it, each hand item's holder slot 0x18 (`ForEachHandSlotItem` 0x006A0ED0, CALL at 0x006B1A07, with `CCItem::CallVisualSlot6`,
/// `SEffectsHolder::RemoveAllEffects` 0x007A1710: the remove handlers run, the effects kept; the visuals stop); after it, and
/// only for an active creature (its byte +0x2C5, tested at 0x006B1B92), slot 0x14 with 0 (`CallVisualSlot5Null`, the
/// events off: [`apply_all_effects`]). The model's own part (its flag 2, the weapons' meshes) is the host's.
pub(crate) fn reapply_hand_item_effects(f: &mut Functions<'_>, creature: u32) {
    let items = f.hand_items(creature);
    for &item in &items {
        f.remove_all_effects_keep(item);
    }
    if f.world.get(creature).is_some_and(|o| o.active) {
        for item in items {
            apply_all_effects(f, item, false);
        }
    }
}

/// What `CCCreature::BuildModel` (0x006BDC70) does for effects once the model is built, in any game mode but loading (the
/// mode's number 9 is the loading mode, `GM_LOADING`; 0x006BE09F compares it): the creature's own effects applied again
/// (holder slot 0x14 with 0, the CALL at 0x006BE0AF) and those of each item in its equipment (the CALL at 0x006BE0F0), the events off. The equipment
/// location's count (`Equipment::GetItemCount`, `ItemLocation::GetItemCount`) is that of the active
/// set's slots, which `equipped` holds. A load reaches the effects when the object is shown ([`crate::world::objects::scene::set_visible`]).
pub(crate) fn build_model_effects(f: &mut Functions<'_>, creature: u32) {
    if f.world.interface.game_mode == crate::gui::GameMode::Loading {
        return;
    }
    apply_all_effects(f, creature, false);
    let items: Vec<u32> = f
        .world
        .get(creature)
        .map_or_else(Vec::new, |o| o.equipped.values().copied().collect());
    for item in items {
        apply_all_effects(f, item, false);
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
/// from the creature itself ([`crate::world::creature::room_visibility::set_shown_in_room`]), and clears the byte only when the chain
/// 0x006BC46C to 0x006BC491 reaches a model with a physics object: the animation base (slot 0x60 of the sub-object at +0x70
/// returns the field +0x154, which `CreateAnimBase` 0x00694DB0 fills), its model holder (+0x18, `AnimModelLods`), the holder's
/// current model (+4), minus 8 for the graphics `Object` (0x006BC485), whose +0x1BC is its physics object (written by
/// `Object::SetPhysicsObject` 0x00542720 when a model takes over another's). No such model: the byte stays set and the next
/// update tries again. The model and its physics object are the host's, which core does not hold, so core clears the byte for
/// every creature outside the party.
// INFERRED: core clears the byte at once for a creature outside the party; the exe requires the creature's model, with its
// physics object (the test at 0x006BC48A), and till then keeps the byte set and runs ApplyShownInRoomFlag again each update.
pub(crate) fn refresh_hand_item_stealth(f: &mut Functions<'_>, creature: u32) {
    let Some(o) = f.world.get(creature) else { return };
    if !o.creature.timers.stealth_dirty {
        return;
    }
    let stealth = o.state.get("stealth").copied().unwrap_or(0) != 0;
    let in_party = crate::game::party::membership::in_party(f.world, creature); // the byte: CALL 0x006BC432 (0x00838210)
    if in_party {
        for item in f.hand_items(creature) {
            if stealth {
                f.apply_hand_item_stealth(item); // the callback pushed at 0x006BC446 (0x006BC360)
            } else {
                // `ClearHandItemStealth` (0x006BC340): the stealth effect off (CALL 0x006BC346), the property visual back.
                f.remove_hand_item_effect(item, STEALTH_ABILITY);
                f.apply_last_on_hit_property_vfx(item, item); // CALL 0x006BC351 (0x00759880)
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
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    fn setup() -> (World, u32, u32) {
        let mut w = World::default();
        let creature = w.hero();
        let area = w.get(creature).unwrap().area;
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        w.get_mut(creature).unwrap().equipped.insert(0, item);
        (w, creature, item)
    }

    /// The abilities of the item's valid effects (an ended one stays listed, invalid, until the item's update).
    fn marks(w: &World, item: u32) -> Vec<i32> {
        let listed = &w.get(item).unwrap().effects;
        listed.iter().filter(|e| !e.invalid).map(|e| e.ability).collect()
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

    fn visual(w: &World, item: u32) -> super::super::EffectData {
        w.get(item).unwrap().effects[0].clone()
    }

    /// 0x006A66CD, 0x006A66F1: the ghost effect is a visual effect (type 4) of duration type 4.
    #[test]
    fn apply_ghost_vfx_to_item_0x006a6690_adds_a_visual_effect_of_duration_type_4() {
        let (mut w, _, item) = setup();
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(item);
        let effects = &f.world.get(item).unwrap().effects;
        assert_eq!(effects.len(), 1);
        assert_eq!(effects[0].kind, TYPE_VISUAL_EFFECT);
        assert_eq!(effects[0].duration_type, DURATION_EQUIPPED);
    }

    /// 0x006A66E8 (`SetInteger(0, 0xBBF)`), 0x006A6704 (+0x44 = 0x249F4): int 0 is the ghost row, the ability the ghost trait.
    #[test]
    fn apply_ghost_vfx_to_item_0x006a6690_carries_the_ghost_row_and_ability() {
        let (mut w, _, item) = setup();
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(item);
        let e = visual(f.world, item);
        assert_eq!(e.ints.first().copied(), Some(GHOST_VFX));
        assert_eq!(e.ability, GHOST_ABILITY);
    }

    /// 0x006A670B..0x006A6712: the creator is the item's own id.
    #[test]
    fn apply_ghost_vfx_to_item_0x006a6690_makes_the_item_its_own_creator() {
        let (mut w, _, item) = setup();
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(item);
        assert_eq!(visual(f.world, item).creator, item);
    }

    /// 0x006A671E: added to the item's holder, its visual applied, nothing already there removed; a second call adds a second.
    #[test]
    fn apply_ghost_vfx_to_item_0x006a6690_adds_beside_what_the_item_holds() {
        let (mut w, creature, item) = setup();
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(item);
        f.world.applied_visuals.clear();
        f.apply_ghost_vfx_to_item(item);
        let effects = &f.world.get(item).unwrap().effects;
        assert_eq!(effects.len(), 2);
        assert!(effects.iter().all(|e| e.ability == GHOST_ABILITY));
        assert_eq!(f.world.applied_visuals, [(item, effects[1].id, GHOST_VFX)]);
        assert!(f.world.get(creature).unwrap().effects.is_empty());
    }

    /// 0x00A652A0 for a nonzero type: each call's effect takes a fresh, nonzero id.
    #[test]
    fn apply_ghost_vfx_to_item_0x006a6690_gives_each_effect_a_fresh_id() {
        let (mut w, _, item) = setup();
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(item);
        f.apply_ghost_vfx_to_item(item);
        let effects = &f.world.get(item).unwrap().effects;
        assert_ne!(effects[0].id, 0);
        assert_ne!(effects[1].id, 0);
        assert_ne!(effects[0].id, effects[1].id);
    }

    /// A creature with an item in each hand slot (main hand, off hand, ranged ammunition), each wearing the ghost effect.
    fn three_hand_items() -> (World, u32, [u32; 3]) {
        let (mut w, creature, main) = setup();
        let area = w.get(creature).unwrap().area;
        let off = w.add(ObjectType::Item, "o", "o", area, Vec3::ZERO);
        let ammo = w.add(ObjectType::Item, "a", "a", area, Vec3::ZERO);
        let equipped = &mut w.get_mut(creature).unwrap().equipped;
        equipped.insert(crate::game::items::SLOT_OFFHAND, off);
        equipped.insert(crate::game::items::SLOT_RANGEDAMMO, ammo);
        let items = [main, off, ammo];
        let mut f = Functions::new(&mut w);
        for item in items {
            f.apply_ghost_vfx_to_item(item);
        }
        (w, creature, items)
    }

    /// 0x006B1A07 (`ForEachHandSlotItem` with `CallVisualSlot6`, `RemoveAllEffects` 0x007A1710): each hand item's effects
    /// are taken off, their visuals stopped, the effects kept on the item.
    #[test]
    fn reapply_gore_threshold_0x006b19b0_takes_off_each_hand_items_effects_and_keeps_them() {
        let (mut w, creature, items) = three_hand_items();
        w.get_mut(creature).unwrap().active = false;
        let mut f = Functions::new(&mut w);
        reapply_hand_item_effects(&mut f, creature);
        for item in items {
            assert_eq!(marks(f.world, item), vec![GHOST_ABILITY], "kept");
            assert!(visual(f.world, item).visual_stopped);
        }
    }

    /// 0x006B1B92, 0x006B1BA2 (`CallVisualSlot5Null`): an active creature's hand items have their effects applied again, the
    /// visual of each made once more.
    #[test]
    fn reapply_gore_threshold_0x006b19b0_applies_an_active_creatures_hand_items_again() {
        let (mut w, creature, items) = three_hand_items();
        let mut f = Functions::new(&mut w);
        f.world.applied_visuals.clear();
        reapply_hand_item_effects(&mut f, creature);
        let made: Vec<_> = items
            .iter()
            .map(|&item| (item, visual(f.world, item).id, GHOST_VFX))
            .collect();
        assert_eq!(f.world.applied_visuals, made);
        assert!(items.iter().all(|&item| !visual(f.world, item).visual_stopped));
    }

    /// The JZ at 0x006B1B99: an inactive creature's hand items keep their effects stopped and none is made again.
    #[test]
    fn reapply_gore_threshold_0x006b19b0_leaves_an_inactive_creatures_hand_items_stopped() {
        let (mut w, creature, items) = three_hand_items();
        w.get_mut(creature).unwrap().active = false;
        let mut f = Functions::new(&mut w);
        f.world.applied_visuals.clear();
        reapply_hand_item_effects(&mut f, creature);
        assert!(f.world.applied_visuals.is_empty());
        assert!(items.iter().all(|&item| visual(f.world, item).visual_stopped));
    }

    /// `ForEachHandSlotItem` (0x006A0ED0) walks the hand slots only: an item worn elsewhere and the creature's own effects are
    /// neither taken off nor applied again.
    #[test]
    fn reapply_gore_threshold_0x006b19b0_touches_only_the_hand_items() {
        let (mut w, creature, _) = three_hand_items();
        let area = w.get(creature).unwrap().area;
        let worn = w.add(ObjectType::Item, "c", "c", area, Vec3::ZERO);
        w.get_mut(creature).unwrap().equipped.insert(5, worn);
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(worn);
        f.apply_ghost_vfx_to_item(creature);
        f.world.get_mut(creature).unwrap().active = false;
        f.world.applied_visuals.clear();
        reapply_hand_item_effects(&mut f, creature);
        assert!(!visual(f.world, worn).visual_stopped);
        let own = f.world.get(creature).unwrap().effects.iter();
        assert!(own.filter(|e| e.ability == GHOST_ABILITY).all(|e| !e.visual_stopped));
        f.world.get_mut(creature).unwrap().active = true;
        reapply_hand_item_effects(&mut f, creature);
        assert!(
            f.world
                .applied_visuals
                .iter()
                .all(|&(o, _, _)| o != worn && o != creature)
        );
    }

    /// `BuildModel` (0x006BDC70): its effects part runs for a changed appearance only (its third argument, tested at 0x006BE004): an
    /// equip's or unequip's `SetAppearance` passes the creature's own appearance, so the creature's effects are not applied again.
    #[test]
    fn build_model_0x006bdc70_applies_the_effects_only_for_a_changed_appearance() {
        let (mut w, creature, _) = setup();
        let mut vfx = super::super::EffectData {
            id: 1,
            kind: TYPE_VISUAL_EFFECT,
            duration_type: super::super::DURATION_PERMANENT,
            creator: creature,
            ints: vec![77],
            visual_stopped: true,
            ..Default::default()
        };
        vfx.ints = vec![77];
        w.get_mut(creature).unwrap().effects.push(vfx);
        crate::game::items::equipment::build_model(&mut Functions::new(&mut w), creature, false);
        assert!(w.get(creature).unwrap().effects[0].visual_stopped);
        crate::game::items::equipment::build_model(&mut Functions::new(&mut w), creature, true);
        assert!(!w.get(creature).unwrap().effects[0].visual_stopped);
    }

    /// apr_base rows by column (table 2), as `CRules::GetString` reads them.
    struct Rows(Vec<(i32, &'static str, &'static str)>);

    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::TABLE_APPEARANCE)
                .then(|| self.0.iter().find(|(r, c, _)| *r == row && *c == column))
                .flatten()
                .map(|(_, _, v)| (*v).to_owned())
        }
    }

    /// Whether `BuildModel` (unchanged appearance) applies the hand item's effect again for a creature of apr_base row `row`.
    fn hand_item_reapplied(rows: &Rows, row: i32) -> bool {
        let (mut w, creature, item) = setup();
        w.get_mut(creature).unwrap().appearance = row;
        let mut f = Functions::new(&mut w);
        f.data = Some(rows);
        f.apply_ghost_vfx_to_item(item);
        f.world.applied_visuals.clear();
        crate::game::items::equipment::build_model(&mut f, creature, false);
        !f.world.applied_visuals.is_empty()
    }

    /// 0x006BDD55, 0x006BDD61: `ReapplyGoreThreshold` runs for a combat humanoid whose model kind is not 1, whether or not
    /// the appearance changed; a model kind of 0 (no ModelType) is not 1.
    #[test]
    fn build_model_0x006bdc70_reapplies_the_hand_items_of_a_combat_humanoid_not_of_kind_1() {
        let rows = Rows(vec![
            (5, "CombatModelTree", "combat_humanoid.anb"),
            (5, "ModelType", "P"),
            (6, "CombatModelTree", "combat_humanoid.anb"),
            (7, "CombatModelTree", "c_wolf_combat.anb"),
            (7, "ModelType", "p"),
        ]);
        assert!(hand_item_reapplied(&rows, 5));
        assert!(hand_item_reapplied(&rows, 6));
        assert!(!hand_item_reapplied(&rows, 7));
    }

    /// 0x006BDD57: a combat humanoid whose model kind is 1 (ModelType s, lowered, or row 0) has its hand items left alone.
    #[test]
    fn build_model_0x006bdc70_skips_the_hand_items_of_a_kind_1_model() {
        let rows = Rows(vec![
            (5, "CombatModelTree", "combat_humanoid.anb"),
            (5, "ModelType", "S"),
            (0, "CombatModelTree", "combat_humanoid.anb"),
            (0, "ModelType", "p"),
        ]);
        assert!(!hand_item_reapplied(&rows, 5));
        assert!(!hand_item_reapplied(&rows, 0));
    }

    /// `BuildModel` (0x006BDC70 at 0x006BE09F): the creature's and its items' effects are applied again in any mode but the
    /// loading mode (9).
    #[test]
    fn the_model_build_applies_the_creatures_and_items_effects_again_except_while_loading() {
        let (mut w, creature, item) = setup();
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(item);
        f.remove_all_effects_keep(item);
        f.world.applied_visuals.clear();
        f.world.interface.game_mode = crate::gui::GameMode::Loading;
        build_model_effects(&mut f, creature);
        assert!(visual(f.world, item).visual_stopped);
        f.world.interface.game_mode = crate::gui::GameMode::Explore;
        build_model_effects(&mut f, creature);
        assert!(!visual(f.world, item).visual_stopped);
        assert_eq!(f.world.applied_visuals.len(), 1);
    }
}
