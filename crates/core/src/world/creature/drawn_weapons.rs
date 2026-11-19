//! `CCCreature`'s weapon trees and its re-check of the drawn weapons: the creature's side of drawing and sheathing. The bytes
//! themselves are its combat record's ([`crate::game::combat::combat_data::CombatData`]).

use crate::game::combat::combat_data::DrawnHand;

/// The hands an animation event 3 to 6 moves (`CCCreature::UpdateWeaponTrees` 0x006A56B0): EquipR and UnequipR the main
/// hand, EquipL and UnequipL the off hand; any other id (the refresh passes 0) both.
pub fn event_hand(id: i32) -> DrawnHand {
    match id {
        3 | 5 => DrawnHand::Main,
        4 | 6 => DrawnHand::Off,
        _ => DrawnHand::Both,
    }
}

/// An equip or unequip animation event (events.gda 3 EquipR, 4 EquipL, 5 UnequipR, 6 UnequipL: `CCCreature::OnEquipAnimationEvent`
/// 0x006AAC00, `HandleEquipAnimationEvent` 0x006A64B0), the creature's side: the event's hand drawn at an Equip (3, 4) and
/// sheathed at an Unequip, whether or not that hand holds anything (`UpdateWeaponTrees` 0x006A56B0 sets the byte before it moves
/// the trees). The weapon's model moving to its node, and the trees' order, are the host's.
pub fn equip_animation_event(o: &mut crate::world::state::object::Object, id: i32) {
    // Only these four reach the handler (`OnEquipAnimationEvent` 0x006AAC00): the clip's other events (the draw's BlendStart, 11,
    // at 0.23 s of a staff's 108) are not UnequipL's or anyone's to move the hands.
    if (3..=6).contains(&id) {
        update_weapon_trees(o, matches!(id, 3 | 4), event_hand(id));
    }
}

/// `CCCreature::UpdateWeaponTrees(isEquip, eventId)` (0x006A56B0): the hand's drawn byte set (`SetWeaponsDrawn` 0x007C33D0,
/// 0x006A590D's two arms), then the animation set's trees moved ([`crate::animation::trees::TreeSet::update_weapon_trees`]),
/// which the host that has the set does in its turn, in order with the creature's other tree orders
/// ([`crate::world::properties::TreeOrder::WeaponTrees`]); a creature with no figure has nothing to move (0x006A591E).
pub fn update_weapon_trees(o: &mut crate::world::state::object::Object, equip: bool, which: DrawnHand) {
    // A `CCCreature` method: an object of another class has no hands to move.
    let Some(c) = o.creature_data_mut() else { return };
    c.combat.set_weapons_drawn(equip, which);
    c.tree_orders
        .push(crate::world::properties::TreeOrder::WeaponTrees { equip });
}

/// `CCCreature::RefreshWieldedWeapons` (0x006A6640), run after an item is equipped or unequipped (`OnItemEquipped` 0x006C16E0,
/// `OnItemUnequipped` 0x006C19F0, the model having been rebuilt): a creature with its weapons drawn keeps them so for any slot
/// but the weapon hands' (0 and 1), where the events 3 and 4 are raised again to hang them; otherwise both hands go to
/// sheathed (`UpdateWeaponTrees(0, 0)`).
pub fn refresh_wielded_weapons(o: &mut crate::world::state::object::Object, slot: i32) {
    if o.creature_data().is_some_and(|c| c.combat.weapons_drawn()) && !matches!(slot, 0 | 1) {
        equip_animation_event(o, 3);
        equip_animation_event(o, 4);
    } else {
        update_weapon_trees(o, false, DrawnHand::Both);
    }
}

/// What `CCCreature::RecheckWeaponsDrawn` (0x006A8580) did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Recheck {
    /// The drawn state is the template's (and `force` is off): nothing.
    Same,
    /// A Sheathing command was queued at the back with no delay: int 0 is 1 (draw) for a template with `WeaponsDrawn`, else 2
    /// (toggle).
    Queued,
    /// The instant form raised the draws (events 3 and 4) of a template with `WeaponsDrawn`: the host takes the combat trees
    /// (`SetCombatTrees(1)`).
    Drawn,
    /// The instant form for a template without `WeaponsDrawn` does nothing.
    Kept,
}

/// `CCCreature::RecheckWeaponsDrawn(instant = 1, force)` (0x006A8580): when `WeaponsDrawn` (0x007C34C0) differs from the
/// template's byte (+0x0A), or `force`, the events 3 and 4 at once for a template that is drawn (the creature's load, 0x006C04C0
/// at 0x006C061C; a look change, `SetItemMaterialType` 0x00756540); nothing for one that is not.
pub fn recheck_instant(o: &mut crate::world::state::object::Object, force: bool) -> Recheck {
    // A `CCCreature` method: an object of another class has nothing drawn to re-check.
    let Some(c) = o.creature_data() else {
        return Recheck::Same;
    };
    let template = c.combat.keeps_weapons_drawn();
    if c.combat.weapons_drawn() == template && !force {
        return Recheck::Same;
    }
    if template {
        equip_animation_event(o, 3);
        equip_animation_event(o, 4);
        Recheck::Drawn
    } else {
        Recheck::Kept
    }
}

/// `RecheckWeaponsDrawn(instant = 0, force)`: the idle re-check's (0x006AB6E0 at 0x006AB7C2) Sheathing queued at the back
/// (`QueueNewCommand(39, ..)`, 0x006A8580), its int 0 1 for a template with `WeaponsDrawn` and 2 (toggle) otherwise, int 1 (the
/// delay) 0.
pub fn recheck_weapons_drawn(world: &mut crate::world::World, creature: u32, force: bool) -> Recheck {
    let Some(o) = world.creature(creature) else {
        return Recheck::Same;
    };
    let template = o.combat.keeps_weapons_drawn();
    if o.combat.weapons_drawn() == template && !force {
        return Recheck::Same;
    }
    world.add_command(
        creature,
        crate::game::commands::CommandData {
            kind: crate::game::commands::SHEATHING,
            ints: vec![if template { 1 } else { 2 }, 0],
            // `QueueNewCommand`'s last argument 0 (`PUSH 0x0` before 0x006A865E): its end sends no COMMAND_COMPLETE.
            silent: true,
            ..Default::default()
        },
    );
    Recheck::Queued
}
