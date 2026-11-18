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
    o.creature.combat.set_weapons_drawn(equip, which);
    o.creature
        .tree_orders
        .push(crate::world::properties::TreeOrder::WeaponTrees { equip });
}

/// `CCCreature::RefreshWieldedWeapons` (0x006A6640), run after an item is equipped or unequipped (`OnItemEquipped` 0x006C16E0,
/// `OnItemUnequipped` 0x006C19F0, the model having been rebuilt): a creature with its weapons drawn keeps them so for any slot
/// but the weapon hands' (0 and 1), where the events 3 and 4 are raised again to hang them; otherwise both hands go to
/// sheathed (`UpdateWeaponTrees(0, 0)`).
pub fn refresh_wielded_weapons(o: &mut crate::world::state::object::Object, slot: i32) {
    if o.creature.combat.weapons_drawn() && !matches!(slot, 0 | 1) {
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
    let template = o.creature.combat.keeps_weapons_drawn();
    if o.creature.combat.weapons_drawn() == template && !force {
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
    let Some(o) = world.get(creature) else {
        return Recheck::Same;
    };
    let template = o.creature.combat.keeps_weapons_drawn();
    if o.creature.combat.weapons_drawn() == template && !force {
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

#[cfg(test)]
mod tests {
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::creature::tests_support::created;
    use crate::world::creature::tests_support::loaded_creature;
    use crate::world::state::object::ObjectType;

    /// `CCCreature::GetWeaponStyle` (0x006A3C30): a creature's style is its combat data's +0x5C as `SetWeaponSetRecord`
    /// last wrote it (0x006A3C3A), never worked out from the hands: with no weapon equipped, a TW record's 3 is still 3. The
    /// script command (GetObjectProperty 0x00668A20) answers the same.
    #[test]
    fn get_weapon_style_reads_the_stored_style() {
        use crate::game::combat::combat_data::WeaponSet;
        use crate::scripting::commands::names::GET_WEAPON_STYLE;
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        for (set, style) in [
            (WeaponSet::OneWeapon, 1),
            (WeaponSet::DualWield, 2),
            (WeaponSet::TwoHanded, 3),
        ] {
            w.get_mut(c).unwrap().creature.combat.set_weapon_set(set);
            assert_eq!(w.get(c).unwrap().creature.combat.weapon_style().number(), style);
            assert_eq!(call(&mut w, c, GET_WEAPON_STYLE, &[O(c)]), [I(style)]);
        }
    }

    /// `CCCreature::GetWeaponStyle` (0x006A3C30): no combat data (+0xC60 null, 0x006A3C38 `JZ`) answers 0 (0x006A3C3E);
    /// so does a creature whose style was never written, and through the script command anything that is not a creature,
    /// even one holding a style.
    #[test]
    fn get_weapon_style_without_one_is_zero() {
        use crate::scripting::commands::names::GET_WEAPON_STYLE;
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        w.get_mut(p)
            .unwrap()
            .creature
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::DualWield);
        assert_eq!(w.get(c).unwrap().creature.combat.weapon_style().number(), 0);
        assert_eq!(call(&mut w, c, GET_WEAPON_STYLE, &[O(c)]), [I(0)]);
        assert_eq!(call(&mut w, c, GET_WEAPON_STYLE, &[O(p)]), [I(0)]);
    }

    /// A creature with its main hand's and off hand's drawn bytes set as given.
    fn creature_drawn(main: bool, off: bool) -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.creature
            .combat
            .set_weapons_drawn(main, crate::game::combat::combat_data::DrawnHand::Main);
        o.creature
            .combat
            .set_weapons_drawn(off, crate::game::combat::combat_data::DrawnHand::Off);
        (w, c)
    }

    /// `which` 0 (0x007C33F7) writes `drawn` to both bytes, +0x08 and +0x09, when drawing and when sheathing.
    #[test]
    fn set_weapons_drawn_both_sets_both_hands() {
        let (mut w, c) = creature_drawn(false, true);
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Both);
        let o = w.get(c).unwrap();
        assert!(o.creature.combat.main_hand_drawn() && o.creature.combat.off_hand_drawn());
        let (mut w, c) = creature_drawn(true, false);
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_weapons_drawn(false, crate::game::combat::combat_data::DrawnHand::Both);
        let o = w.get(c).unwrap();
        assert!(!o.creature.combat.main_hand_drawn() && !o.creature.combat.off_hand_drawn());
    }

    /// `which` 1 (0x007C33ED) writes only the main hand's byte (+0x08); the off hand's keeps its value.
    #[test]
    fn set_weapons_drawn_main_sets_only_the_main_hand() {
        for off in [false, true] {
            let (mut w, c) = creature_drawn(!off, off);
            w.get_mut(c)
                .unwrap()
                .creature
                .combat
                .set_weapons_drawn(off, crate::game::combat::combat_data::DrawnHand::Main);
            let o = w.get(c).unwrap();
            assert_eq!(o.creature.combat.main_hand_drawn(), off);
            assert_eq!(o.creature.combat.off_hand_drawn(), off, "the off hand keeps its byte");
            let (mut w, c) = creature_drawn(off, off);
            w.get_mut(c)
                .unwrap()
                .creature
                .combat
                .set_weapons_drawn(!off, crate::game::combat::combat_data::DrawnHand::Main);
            let o = w.get(c).unwrap();
            assert_eq!(o.creature.combat.main_hand_drawn(), !off);
            assert_eq!(o.creature.combat.off_hand_drawn(), off, "the off hand keeps its byte");
        }
    }

    /// `which` 2 (0x007C33E3) writes only the off hand's byte (+0x09); the main hand's keeps its value.
    #[test]
    fn set_weapons_drawn_off_sets_only_the_off_hand() {
        for main in [false, true] {
            let (mut w, c) = creature_drawn(main, main);
            w.get_mut(c)
                .unwrap()
                .creature
                .combat
                .set_weapons_drawn(!main, crate::game::combat::combat_data::DrawnHand::Off);
            let o = w.get(c).unwrap();
            assert_eq!(o.creature.combat.off_hand_drawn(), !main);
            assert_eq!(
                o.creature.combat.main_hand_drawn(),
                main,
                "the main hand keeps its byte"
            );
        }
    }

    /// Mode 0 (0x006C0509): `RecheckWeaponsDrawn(1, 0)` (0x006C061C) raises both hands' draws at once for a template with
    /// WeaponsDrawn whose weapons are sheathed.
    #[test]
    fn on_model_loaded_draws_a_drawn_templates_weapons_at_once() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        crate::world::creature::model_loaded::on_model_loaded(
            &mut crate::scripting::commands::Functions::new(&mut w),
            c,
            crate::world::creature::model_loaded::MODEL_LOADED,
        );
        let o = w.get(c).unwrap();
        assert!(
            o.creature.combat.main_hand_drawn()
                && o.creature.combat.off_hand_drawn()
                && o.creature.combat.weapons_drawn()
        );
        assert_eq!(
            o.creature.tree_orders.len(),
            2,
            "the events 3 and 4, one tree order each"
        );
    }

    /// 0x006C20CD: the load's appearance runs the model's first mode (`OnModelLoaded` 0x006C04C0): a drawn template's weapons
    /// are raised at once and the statue byte is given to SetIsStatue.
    #[test]
    fn on_created_0x006c2010_runs_the_model_loaded_mode() {
        let (mut w, c) = loaded_creature();
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        created(&mut w, c);
        let o = w.get(c).unwrap();
        assert!(o.creature.combat.main_hand_drawn() && o.creature.combat.off_hand_drawn());
        assert_eq!(o.creature.tree_orders.len(), 2, "the events 3 and 4 once each");
    }
}

#[cfg(test)]
mod hands {
    use super::*;
    use crate::game::combat::tests::call;
    use crate::math::Vec3;
    use crate::scripting::commands::names::GET_WEAPONS_UNSHEATHED_STATUS;
    use crate::scripting::value::Value::Int as I;
    use crate::scripting::value::Value::Object as O;
    use crate::world::World;
    use crate::world::creature::tests_support::made;
    use crate::world::state::object::ObjectType;

    fn creature(record: i32) -> (World, u32) {
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(record));
        (w, c)
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): both drawn bytes +8 and +9 are 0 (0x007C3802, 0x007C3805), so neither
    /// hand is drawn and GetWeaponsUnsheathedStatus answers 0.
    #[test]
    fn combat_data_0x007c37a0_starts_with_both_hands_sheathed() {
        let (mut w, c) = made();
        let o = w.get(c).unwrap();
        assert!(!o.creature.combat.main_hand_drawn() && !o.creature.combat.off_hand_drawn());
        assert!(!o.creature.combat.weapons_drawn());
        assert_eq!(call(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]), [I(0)]);
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the weapon set record +0x1C is `s_weaponSetNone`, -1 (CombatTreeSetRecord's
    /// constructor 0x006A4450, the store at 0x006A44A7): `WeaponsDrawn` (0x007C34C0) reads it as the none record, drawn by
    /// the main hand alone, where WS or DW (1, 3) would need both.
    #[test]
    fn combat_data_0x007c37a0_starts_with_the_none_weapon_set_record() {
        let (mut w, c) = made();
        let o = w.get_mut(c).unwrap();
        o.creature.combat.set_weapons_drawn(true, DrawnHand::Main);
        assert!(o.creature.combat.weapons_drawn());
        for both in [1, 3] {
            let (mut w, c) = made();
            let o = w.get_mut(c).unwrap();
            o.creature
                .combat
                .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(both));
            o.creature.combat.set_weapons_drawn(true, DrawnHand::Main);
            assert!(!o.creature.combat.weapons_drawn(), "{both}");
        }
    }

    /// `CCCombatData::CCCombatData` (0x007C37A0): the weapon style +0x5C is 0, none (0x007C3811).
    #[test]
    fn combat_data_0x007c37a0_starts_with_no_weapon_style() {
        let (mut w, c) = made();
        assert_eq!(w.get(c).unwrap().creature.combat.weapon_style().number(), 0);
        assert_eq!(
            call(&mut w, c, crate::scripting::commands::names::GET_WEAPON_STYLE, &[O(c)]),
            [I(0)]
        );
    }

    /// A sword and shield (WS) is drawn for the scripts only once both hands are: its draw clip raises the left hand's event
    /// (EquipL, 0.30 s) before the right's (EquipR, 0.63 s), and GetWeaponsUnsheathedStatus answers 1 after the second
    /// (`WeaponsDrawn` 0x007C34C0). A one-hander is drawn with the main hand alone.
    #[test]
    fn a_two_handed_style_is_drawn_when_both_hands_are() {
        let (mut w, c) = creature(1);
        for (event, answer) in [(4, 0), (3, 1)] {
            equip_animation_event(w.get_mut(c).unwrap(), event);
            assert_eq!(
                call(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]),
                [I(answer)],
                "after event {event}"
            );
        }
        let (mut w, c) = creature(0);
        equip_animation_event(w.get_mut(c).unwrap(), 4);
        assert_eq!(call(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]), [I(0)]);
        equip_animation_event(w.get_mut(c).unwrap(), 3);
        assert_eq!(call(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]), [I(1)]);
    }

    /// The sheathe's first event (UnequipR) leaves the shield hand drawn, though the creature no longer counts as drawn; the
    /// second finishes it. A staff's sheathe clip that fires UnequipL moves no hand it holds: its main hand stays drawn.
    #[test]
    fn a_sheathe_event_moves_its_own_hand_alone() {
        let (mut w, c) = creature(1);
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_weapons_drawn(true, DrawnHand::Both);
        equip_animation_event(w.get_mut(c).unwrap(), 5);
        let o = w.get(c).unwrap();
        assert!(
            !o.creature.combat.main_hand_drawn() && o.creature.combat.off_hand_drawn(),
            "only the main hand sheathed"
        );
        assert!(!o.creature.combat.weapons_drawn());
        equip_animation_event(w.get_mut(c).unwrap(), 6);
        assert!(!w.get(c).unwrap().creature.combat.off_hand_drawn());

        let (mut w, staff) = creature(-1);
        w.get_mut(staff)
            .unwrap()
            .creature
            .combat
            .set_weapons_drawn(true, DrawnHand::Both);
        equip_animation_event(w.get_mut(staff).unwrap(), 6);
        assert!(
            w.get(staff).unwrap().creature.combat.weapons_drawn(),
            "UnequipL does not sheathe a main-hand staff"
        );
    }

    /// The drawn bytes (main, off) of a creature, read back.
    fn bytes(w: &World, c: u32) -> (bool, bool) {
        let o = w.get(c).unwrap();
        (o.creature.combat.main_hand_drawn(), o.creature.combat.off_hand_drawn())
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0) on each hand's other byte: the event's own hand takes `drawn`, the other
    /// keeps what it had, whichever that was.
    fn moves_its_own_hand(event: i32, main: bool, drawn: bool) {
        for other in [false, true] {
            let (mut w, c) = creature(-1);
            let o = w.get_mut(c).unwrap();
            o.creature
                .combat
                .set_weapons_drawn(!drawn, if main { DrawnHand::Main } else { DrawnHand::Off });
            o.creature
                .combat
                .set_weapons_drawn(other, if main { DrawnHand::Off } else { DrawnHand::Main });
            equip_animation_event(w.get_mut(c).unwrap(), event);
            let want = if main { (drawn, other) } else { (other, drawn) };
            assert_eq!(bytes(&w, c), want, "event {event}, other hand {other}");
        }
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): EquipR (3) passes isEquip 1 (0x006A6604) and the event to `UpdateWeaponTrees`
    /// (0x006A56B0), which sets the main hand's byte (hand 1 at 0x006A58EB) alone.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_equip_r_draws_the_main_hand() {
        moves_its_own_hand(3, true, true);
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): EquipL (4) passes isEquip 1 (0x006A6609), and the off hand's byte (hand 2 at
    /// 0x006A58E1) alone is set.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_equip_l_draws_the_off_hand() {
        moves_its_own_hand(4, false, true);
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): UnequipR (5) passes isEquip 0 (0x006A6609), clearing the main hand's byte alone.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_unequip_r_sheathes_the_main_hand() {
        moves_its_own_hand(5, true, false);
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): UnequipL (6) passes isEquip 0, clearing the off hand's byte alone.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_unequip_l_sheathes_the_off_hand() {
        moves_its_own_hand(6, false, false);
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): isEquip is the event id's alone (0x006A6601-0x006A6610), so a creature
    /// holding nothing has each hand's byte set and cleared all the same.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_moves_an_empty_hand() {
        let (mut w, c) = creature(-1);
        equip_animation_event(w.get_mut(c).unwrap(), 3);
        equip_animation_event(w.get_mut(c).unwrap(), 4);
        assert_eq!(bytes(&w, c), (true, true));
        equip_animation_event(w.get_mut(c).unwrap(), 5);
        equip_animation_event(w.get_mut(c).unwrap(), 6);
        assert_eq!(bytes(&w, c), (false, false));
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0): each event calls `UpdateWeaponTrees` once (0x006A661D), equip for 3 and 4
    /// and not for 5 and 6, in the order raised.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_orders_the_weapon_trees_once_each() {
        use crate::world::properties::TreeOrder::WeaponTrees;
        for (event, equip) in [(3, true), (4, true), (5, false), (6, false)] {
            let (mut w, c) = creature(-1);
            w.get_mut(c).unwrap().creature.tree_orders.clear();
            equip_animation_event(w.get_mut(c).unwrap(), event);
            assert_eq!(
                w.get(c).unwrap().creature.tree_orders,
                [WeaponTrees { equip }],
                "event {event}"
            );
        }
    }

    /// `HandleEquipAnimationEvent` (0x006A64B0) with `WeaponsDrawn` (0x007C34C0): a weapon and shield (record 1) is drawn
    /// after EquipL then EquipR, and after UnequipR then UnequipL both bytes are clear and it is not.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_a_draw_then_a_sheathe_of_both_hands() {
        let (mut w, c) = creature(1);
        equip_animation_event(w.get_mut(c).unwrap(), 4);
        equip_animation_event(w.get_mut(c).unwrap(), 3);
        assert_eq!(bytes(&w, c), (true, true));
        assert!(w.get(c).unwrap().creature.combat.weapons_drawn());
        equip_animation_event(w.get_mut(c).unwrap(), 5);
        equip_animation_event(w.get_mut(c).unwrap(), 6);
        assert_eq!(bytes(&w, c), (false, false));
        assert!(!w.get(c).unwrap().creature.combat.weapons_drawn());
    }

    /// `CCCreature::OnAnimationEvent` (0x006C0BF0) hands only events 3 to 6 to `OnEquipAnimationEvent` (0x006AAC00), so any
    /// other id moves neither hand of a drawn creature and orders no trees.
    #[test]
    fn handle_equip_animation_event_0x006a64b0_other_events_do_nothing() {
        let (mut w, c) = creature(1);
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_weapons_drawn(true, DrawnHand::Both);
        w.get_mut(c).unwrap().creature.tree_orders.clear();
        for id in [0, 1, 2, 7, 8, 11] {
            equip_animation_event(w.get_mut(c).unwrap(), id);
        }
        assert_eq!(bytes(&w, c), (true, true));
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
    }

    /// Changing the item in a weapon hand sheathes a drawn creature (the model is rebuilt with the weapon sheathed); changing
    /// another slot keeps it drawn, both hands raised again (`RefreshWieldedWeapons` 0x006A6640).
    #[test]
    fn equipping_a_weapon_sheathes_and_other_gear_does_not() {
        let (mut w, c) = creature(1);
        w.get_mut(c)
            .unwrap()
            .creature
            .combat
            .set_weapons_drawn(true, DrawnHand::Both);
        refresh_wielded_weapons(w.get_mut(c).unwrap(), 2);
        assert!(w.get(c).unwrap().creature.combat.weapons_drawn());
        refresh_wielded_weapons(w.get_mut(c).unwrap(), 1);
        let o = w.get(c).unwrap();
        assert!(!o.creature.combat.main_hand_drawn() && !o.creature.combat.off_hand_drawn());
    }

    /// A creature whose template has WeaponsDrawn is brought to both hands drawn at its load, after its equipment (which
    /// sheathes), and to nothing without it; the idle re-check queues the draw, or the toggle, with no delay
    /// (`RecheckWeaponsDrawn` 0x006A8580).
    #[test]
    fn the_load_restores_both_hands_for_a_template_that_is_drawn() {
        let (mut w, c) = creature(3);
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        refresh_wielded_weapons(w.get_mut(c).unwrap(), 0);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Drawn);
        let o = w.get(c).unwrap();
        assert!(
            o.creature.combat.main_hand_drawn()
                && o.creature.combat.off_hand_drawn()
                && o.creature.combat.weapons_drawn()
        );
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Same);

        let (mut w, plain) = creature(0);
        assert_eq!(recheck_instant(w.get_mut(plain).unwrap(), false), Recheck::Same);
        assert!(!w.get(plain).unwrap().creature.combat.weapons_drawn());

        let (mut w, c) = creature(0);
        w.get_mut(c).unwrap().creature.combat.set_keeps_weapons_drawn(true);
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        assert_eq!(
            w.get(c).unwrap().commands.back().map(|q| q.ints.clone()),
            Some(vec![1, 0])
        );
    }

    /// A creature for `RecheckWeaponsDrawn` (0x006A8580): a dual-weapon record, both hands' bytes `drawn`, the template's
    /// byte (+0xC60 +0x0A) `template`, no tree order or command left over.
    fn rechecked(drawn: bool, template: bool) -> (World, u32) {
        let (mut w, c) = creature(3);
        let o = w.get_mut(c).unwrap();
        o.creature.combat.set_weapons_drawn(drawn, DrawnHand::Both);
        o.creature.combat.set_keeps_weapons_drawn(template);
        o.creature.tree_orders.clear();
        (w, c)
    }

    /// `RecheckWeaponsDrawn` (0x006A8580): `WeaponsDrawn` equal to the template's byte with force off returns 0 at once
    /// (0x006A85B3-0x006A85BE), in either form: no command, no hand moved, no trees ordered.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_does_nothing_where_drawn_is_the_templates() {
        for state in [false, true] {
            let (mut w, c) = rechecked(state, state);
            assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Same);
            assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Same);
            let o = w.get(c).unwrap();
            assert!(o.commands.is_empty() && o.current.is_none(), "drawn {state}");
            assert_eq!(bytes(&w, c), (state, state));
            assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
        }
    }

    /// `RecheckWeaponsDrawn` (0x006A8580): force (`CMP [ESP+0x24], 0` at 0x006A85B7) acts though the drawn state already is
    /// the template's: the queued form queues its Sheathing, the instant form raises the draws of a drawn template.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_force_acts_on_an_equal_state() {
        let (mut w, c) = rechecked(true, true);
        assert_eq!(recheck_weapons_drawn(&mut w, c, true), Recheck::Queued);
        assert_eq!(w.get(c).unwrap().commands.len(), 1);

        let (mut w, c) = rechecked(true, true);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), true), Recheck::Drawn);
        assert_eq!(w.get(c).unwrap().creature.tree_orders.len(), 2);

        let (mut w, c) = rechecked(false, false);
        assert_eq!(recheck_weapons_drawn(&mut w, c, true), Recheck::Queued);
        assert_eq!(w.get(c).unwrap().commands.back().map(|q| q.ints[0]), Some(2));
    }

    /// `RecheckWeaponsDrawn(0, ..)` (0x006A8580) with a drawn template and sheathed hands: a Sheathing (39) queued at the back
    /// with int 0 1, a draw (`MOV EBX, 1` at 0x006A8611, `SetInteger(0, EBX)` 0x006A864A); the answer 1.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_queues_a_draw_for_a_drawn_template() {
        let (mut w, c) = rechecked(false, true);
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        let q = w.get(c).unwrap().commands.back().cloned().unwrap();
        assert_eq!((q.kind, q.ints[0]), (crate::game::commands::SHEATHING, 1));
    }

    /// `RecheckWeaponsDrawn(0, ..)` (0x006A8580) with a template that is not drawn and drawn hands: the Sheathing's int 0 is
    /// 2, the toggle (`MOV EBX, 2` at 0x006A860A).
    #[test]
    fn recheck_weapons_drawn_0x006a8580_queues_the_toggle_for_a_sheathed_template() {
        let (mut w, c) = rechecked(true, false);
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        let q = w.get(c).unwrap().commands.back().cloned().unwrap();
        assert_eq!((q.kind, q.ints[0]), (crate::game::commands::SHEATHING, 2));
    }

    /// `RecheckWeaponsDrawn(0, ..)` (0x006A8580): `QueueNewCommand`'s last argument is 0 (0x006A864F-0x006A8657), so the
    /// Sheathing sends no COMMAND_COMPLETE; it goes in at the back, behind a command already queued, and the queued form
    /// moves no hand itself.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_queues_a_silent_sheathing_at_the_back() {
        let (mut w, c) = rechecked(false, true);
        w.add_command(
            c,
            crate::game::commands::CommandData {
                kind: crate::game::commands::WAIT,
                ..Default::default()
            },
        );
        let before = w.get(c).unwrap().commands.len();
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), before + 1);
        let q = o.commands.back().unwrap();
        assert_eq!((q.kind, q.silent), (crate::game::commands::SHEATHING, true));
        assert_eq!(bytes(&w, c), (false, false));
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
    }

    /// `RecheckWeaponsDrawn(1, ..)` (0x006A8580) with a drawn template and sheathed hands: `SetCombatTrees(1)` (0x006A85EC, the
    /// host's on [`Recheck::Drawn`]), then events 3 and 4 (0x006A85F5, 0x006A85FE) draw both hands, each ordering the weapon
    /// trees; no command is queued.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_instant_draws_both_hands_for_a_drawn_template() {
        use crate::world::properties::TreeOrder::WeaponTrees;
        let (mut w, c) = rechecked(false, true);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Drawn);
        let o = w.get(c).unwrap();
        assert_eq!(bytes(&w, c), (true, true));
        assert!(o.creature.combat.weapons_drawn());
        assert_eq!(
            o.creature.tree_orders,
            [WeaponTrees { equip: true }, WeaponTrees { equip: true }]
        );
        assert!(o.commands.is_empty() && o.current.is_none());
    }

    /// `RecheckWeaponsDrawn(1, ..)` (0x006A8580) with a template that is not drawn and drawn hands: nothing (`JNZ 0x006A8663`
    /// at 0x006A85E6), the hands left drawn, yet the answer 1, not the equal state's 0.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_instant_keeps_a_sheathed_templates_hands() {
        let (mut w, c) = rechecked(true, false);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Kept);
        assert_eq!(bytes(&w, c), (true, true));
        let o = w.get(c).unwrap();
        assert!(o.creature.tree_orders.is_empty() && o.commands.is_empty());
    }

    /// `RecheckWeaponsDrawn(1, 0)` (0x006A8580) twice on a drawn template: the first draws both hands, and the second finds
    /// `WeaponsDrawn` (0x007C34C0) equal to the template's byte and returns 0 with nothing more ordered.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_instant_again_after_the_draw_does_nothing() {
        let (mut w, c) = rechecked(false, true);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Drawn);
        w.get_mut(c).unwrap().creature.tree_orders.clear();
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), false), Recheck::Same);
        assert!(w.get(c).unwrap().creature.tree_orders.is_empty());
        assert_eq!(bytes(&w, c), (true, true));
    }

    /// `RecheckWeaponsDrawn` (0x006A8580) compares with `WeaponsDrawn` (0x007C34C0), not with a hand's byte: a weapon and shield
    /// (record 1) with the main hand alone drawn is not drawn, so a drawn template still queues the draw.
    #[test]
    fn recheck_weapons_drawn_0x006a8580_compares_weapons_drawn_not_one_hand() {
        let (mut w, c) = creature(1);
        let o = w.get_mut(c).unwrap();
        o.creature.combat.set_weapons_drawn(true, DrawnHand::Main);
        o.creature.combat.set_keeps_weapons_drawn(true);
        assert_eq!(recheck_weapons_drawn(&mut w, c, false), Recheck::Queued);
        assert_eq!(w.get(c).unwrap().commands.back().map(|q| q.ints[0]), Some(1));
    }
}
