//! The creature's requirements: its drawn weapons, the hands' bytes the equip events move, what a script reads of them,
//! and the re-checks against the template (`CCCreature::UpdateWeaponTrees`, `RefreshWieldedWeapons`,
//! `RecheckWeaponsDrawn`).

use super::*;
use crate::game::combat::combat_data::WeaponSet;
use crate::scripting::commands::names::{GET_WEAPON_STYLE, GET_WEAPONS_UNSHEATHED_STATUS};
use crate::world::creature::drawn_weapons::{
    Recheck, equip_animation_event, recheck_instant, recheck_weapons_drawn, refresh_wielded_weapons,
};
use crate::world::creature::model_loaded::{MODEL_LOADED, on_created, on_model_loaded};
use crate::world::properties::TreeOrder::{self, WeaponTrees};

/// The weapon-set records the rows name (`WeaponSet::of_id`): none, one weapon, weapon and shield, dual.
const NONE: i32 = -1;
const ONE: i32 = 0;
const SHIELD: i32 = 1;
const DUAL: i32 = 3;

/// The hands' drawn bytes, main and off, as the host hangs the weapons by them.
type Hands = (bool, bool);
const SHEATHED: Hands = (false, false);
const MAIN: Hands = (true, false);
const OFF: Hands = (false, true);
const BOTH: Hands = (true, true);

fn hands(w: &World, c: u32) -> Hands {
    let combat = &crate::test_support::creature_data(w.get(c).unwrap()).combat;
    (combat.main_hand_drawn(), combat.off_hand_drawn())
}

fn tree_orders(w: &World, c: u32) -> Vec<TreeOrder> {
    crate::test_support::creature_data(w.get(c).unwrap())
        .tree_orders
        .clone()
}

/// When an equip animation event (3 to 6) reaches the creature, the creature shall immediately draw (3, 4) or sheathe
/// (5, 6) its hand alone, held or empty, ordering its weapon trees once; others move nothing. [OnEquipAnimationEvent
/// 0x006AAC00, HandleEquipAnimationEvent 0x006A64B0: 0x006A6601-0x006A661D; UpdateWeaponTrees 0x006A56B0: 0x006A58E1,
/// 0x006A58EB; SetWeaponsDrawn 0x007C33D0]
#[test]
fn an_equip_event_draws_or_sheathes_its_own_hand() {
    struct Row {
        case: &'static str,
        event: i32,
        before: Hands,
        after: Hands,
        orders_equip: Option<bool>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "EquipR, the off hand sheathed", event: 3, before: SHEATHED, after: MAIN, orders_equip: Some(true) },
        Row { case: "EquipR, the off hand drawn", event: 3, before: OFF, after: BOTH, orders_equip: Some(true) },
        Row { case: "EquipL, the main hand sheathed", event: 4, before: SHEATHED, after: OFF, orders_equip: Some(true) },
        Row { case: "EquipL, the main hand drawn", event: 4, before: MAIN, after: BOTH, orders_equip: Some(true) },
        Row { case: "UnequipR, the off hand drawn", event: 5, before: BOTH, after: OFF, orders_equip: Some(false) },
        Row { case: "UnequipR, the off hand sheathed", event: 5, before: MAIN, after: SHEATHED, orders_equip: Some(false) },
        Row { case: "UnequipL, the main hand drawn", event: 6, before: BOTH, after: MAIN, orders_equip: Some(false) },
        Row { case: "UnequipL, the main hand sheathed", event: 6, before: OFF, after: SHEATHED, orders_equip: Some(false) },
        Row { case: "event 0", event: 0, before: BOTH, after: BOTH, orders_equip: None },
        Row { case: "event 2", event: 2, before: BOTH, after: BOTH, orders_equip: None },
        Row { case: "event 7", event: 7, before: BOTH, after: BOTH, orders_equip: None },
        Row { case: "event 11, the draw's BlendStart", event: 11, before: BOTH, after: BOTH, orders_equip: None },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        // Holding nothing (no record): the event's id alone decides.
        arm(&mut w, c, NONE, row.before.0, row.before.1, false);
        equip_animation_event(w.get_mut(c).unwrap(), row.event);
        assert_eq!(hands(&w, c), row.after, "{}", row.case);
        let orders: Vec<TreeOrder> = row
            .orders_equip
            .map(|equip| WeaponTrees { equip })
            .into_iter()
            .collect();
        assert_eq!(tree_orders(&w, c), orders, "{}", row.case);
    }
}

/// When a script asks GetWeaponsUnsheathedStatus, the creature shall immediately answer 1 when its weapon set's hands
/// are drawn (the main hand for one weapon or none, both for shield or dual), else 0. [WeaponsDrawn 0x007C34C0;
/// CombatTreeSetRecord 0x006A4450: 0x006A44A7; CCCombatData 0x007C37A0: 0x007C3802, 0x007C3805]
#[test]
fn the_unsheathed_status_asks_the_weapon_sets_hands() {
    struct Row {
        case: &'static str,
        record: Option<i32>,
        hands: Hands,
        answer: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "as made: no record, both sheathed", record: None, hands: SHEATHED, answer: 0 },
        Row { case: "one weapon, the main hand drawn", record: Some(ONE), hands: MAIN, answer: 1 },
        Row { case: "one weapon, the off hand alone", record: Some(ONE), hands: OFF, answer: 0 },
        Row { case: "no record, the main hand drawn", record: Some(NONE), hands: MAIN, answer: 1 },
        Row { case: "weapon and shield, the off hand alone", record: Some(SHIELD), hands: OFF, answer: 0 },
        Row { case: "weapon and shield, the main hand alone", record: Some(SHIELD), hands: MAIN, answer: 0 },
        Row { case: "weapon and shield, both", record: Some(SHIELD), hands: BOTH, answer: 1 },
        Row { case: "dual, the main hand alone", record: Some(DUAL), hands: MAIN, answer: 0 },
        Row { case: "dual, both", record: Some(DUAL), hands: BOTH, answer: 1 },
        Row { case: "weapon and shield, sheathed", record: Some(SHIELD), hands: SHEATHED, answer: 0 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        if let Some(record) = row.record {
            arm(&mut w, c, record, row.hands.0, row.hands.1, false);
        }
        assert_eq!(hands(&w, c), row.hands, "{}", row.case);
        assert_eq!(
            int(&mut w, c, GET_WEAPONS_UNSHEATHED_STATUS, &[O(c)]),
            row.answer,
            "{}",
            row.case
        );
    }
}

/// When the creature's weapon-set record is written, the creature shall immediately answer GetWeaponStyle its style (1
/// one weapon, 2 dual, 3 two-handed), hands aside; 0 with none written or for no creature. [GetWeaponStyle 0x006A3C30:
/// 0x006A3C3A, 0x006A3C3E; GetObjectProperty 0x00668A20; CCCombatData 0x007C37A0: 0x007C3811]
#[test]
fn the_weapon_style_is_the_records_as_written() {
    struct Row {
        case: &'static str,
        creature: bool,
        set: Option<WeaponSet>,
        answer: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "one weapon", creature: true, set: Some(WeaponSet::OneWeapon), answer: 1 },
        Row { case: "dual", creature: true, set: Some(WeaponSet::DualWield), answer: 2 },
        Row { case: "two-handed, no weapon equipped", creature: true, set: Some(WeaponSet::TwoHanded), answer: 3 },
        Row { case: "never written", creature: true, set: None, answer: 0 },
        Row { case: "a placeable holding a style", creature: false, set: Some(WeaponSet::DualWield), answer: 0 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let o = if row.creature {
            creature(&mut w, area, 0, Vec3::ZERO)
        } else {
            placeable(&mut w, area, Vec3::ZERO)
        };
        if let Some(set) = row.set {
            // `SetWeaponSetRecord`'s write of the record and its style (+0x1C, +0x5C).
            if let Some(c) = w.creature_mut(o) {
                c.combat.set_weapon_set(set);
            }
        }
        assert_eq!(int(&mut w, o, GET_WEAPON_STYLE, &[O(o)]), row.answer, "{}", row.case);
    }
}

/// When an item is equipped or unequipped, the creature shall immediately keep drawn weapons drawn for a slot other
/// than the two weapon hands (both draws raised again), and sheathe both hands otherwise. [RefreshWieldedWeapons
/// 0x006A6640; OnItemEquipped 0x006C16E0, OnItemUnequipped 0x006C19F0]
#[test]
fn a_change_of_gear_keeps_or_sheathes_the_weapons() {
    struct Row {
        case: &'static str,
        before: Hands,
        slot: i32,
        after: Hands,
        orders_equip: &'static [bool],
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "drawn, another slot: kept drawn", before: BOTH, slot: 2, after: BOTH, orders_equip: &[true, true] },
        Row { case: "drawn, the main hand's slot: sheathed", before: BOTH, slot: 0, after: SHEATHED, orders_equip: &[false] },
        Row { case: "drawn, the off hand's slot: sheathed", before: BOTH, slot: 1, after: SHEATHED, orders_equip: &[false] },
        Row { case: "sheathed, another slot: sheathed", before: SHEATHED, slot: 2, after: SHEATHED, orders_equip: &[false] },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        arm(&mut w, c, SHIELD, row.before.0, row.before.1, false);
        refresh_wielded_weapons(w.get_mut(c).unwrap(), row.slot);
        assert_eq!(hands(&w, c), row.after, "{}", row.case);
        let orders: Vec<TreeOrder> = row.orders_equip.iter().map(|&equip| WeaponTrees { equip }).collect();
        assert_eq!(tree_orders(&w, c), orders, "{}", row.case);
    }
}

/// When the idle re-check finds WeaponsDrawn unlike the template's byte, or is forced, the creature shall immediately
/// queue a silent Sheathing (39) at the back, int 0 1 for a drawn template else 2, int 1 0. [RecheckWeaponsDrawn
/// 0x006A8580: 0x006A85B3-0x006A85BE, 0x006A860A, 0x006A8611, 0x006A864A, 0x006A864F-0x006A8657]
#[test]
fn the_idle_recheck_queues_a_sheathing_where_the_template_differs() {
    struct Row {
        case: &'static str,
        record: i32,
        hands: Hands,
        template: bool,
        force: bool,
        int0: Option<i32>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "drawn as the template", record: DUAL, hands: BOTH, template: true, force: false, int0: None },
        Row { case: "sheathed as the template", record: DUAL, hands: SHEATHED, template: false, force: false, int0: None },
        Row { case: "a drawn template sheathed: the draw", record: DUAL, hands: SHEATHED, template: true, force: false, int0: Some(1) },
        Row { case: "a sheathed template drawn: the toggle", record: DUAL, hands: BOTH, template: false, force: false, int0: Some(2) },
        Row { case: "forced, drawn as the template: the draw", record: DUAL, hands: BOTH, template: true, force: true, int0: Some(1) },
        Row { case: "forced, sheathed as the template: the toggle", record: DUAL, hands: SHEATHED, template: false, force: true, int0: Some(2) },
        Row { case: "weapon and shield by the main hand alone is not drawn", record: SHIELD, hands: MAIN, template: true, force: false, int0: Some(1) },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        arm(&mut w, c, row.record, row.hands.0, row.hands.1, row.template);
        queue_command(&mut w, c, crate::game::commands::WAIT);
        let answer = recheck_weapons_drawn(&mut w, c, row.force);
        let o = w.orders(c).unwrap();
        let behind: Vec<(i32, Vec<i32>, bool)> = o
            .commands
            .iter()
            .skip(1)
            .map(|q| (q.kind, q.ints.clone(), q.silent))
            .collect();
        let want: Vec<(i32, Vec<i32>, bool)> = row
            .int0
            .map(|int0| (crate::game::commands::SHEATHING, vec![int0, 0], true))
            .into_iter()
            .collect();
        assert_eq!(behind, want, "{}: behind the WAIT already queued", row.case);
        let queued = if row.int0.is_some() {
            Recheck::Queued
        } else {
            Recheck::Same
        };
        assert_eq!(answer, queued, "{}", row.case);
        assert_eq!(hands(&w, c), row.hands, "{}: no hand moved", row.case);
        assert!(tree_orders(&w, c).is_empty(), "{}", row.case);
    }
}

/// When the creature's model is first loaded, the creature shall immediately raise both draws (events 3 and 4) if its
/// template's byte is set and WeaponsDrawn is not, and move no hand otherwise. [OnModelLoaded 0x006C04C0: 0x006C0616,
/// 0x006C061C; OnCreated 0x006C2010: 0x006C20CD; RecheckWeaponsDrawn 0x006A8580: 0x006A85E6, 0x006A85F5, 0x006A85FE]
#[test]
fn the_model_load_draws_a_drawn_templates_weapons() {
    struct Row {
        case: &'static str,
        at_load_end: bool,
        record: i32,
        before: Hands,
        template: bool,
        after: Hands,
        draws: usize,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a drawn template sheathed", at_load_end: false, record: ONE, before: SHEATHED, template: true, after: BOTH, draws: 2 },
        Row { case: "the load's end runs the same", at_load_end: true, record: ONE, before: SHEATHED, template: true, after: BOTH, draws: 2 },
        Row { case: "a drawn template drawn already", at_load_end: false, record: DUAL, before: BOTH, template: true, after: BOTH, draws: 0 },
        Row { case: "a template not drawn, drawn hands kept", at_load_end: false, record: DUAL, before: BOTH, template: false, after: BOTH, draws: 0 },
        Row { case: "a template not drawn, sheathed", at_load_end: false, record: ONE, before: SHEATHED, template: false, after: SHEATHED, draws: 0 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        arm(&mut w, c, row.record, row.before.0, row.before.1, row.template);
        let mut f = crate::scripting::delivery::functions(&mut w);
        if row.at_load_end {
            on_created(&mut f.game, c);
        } else {
            on_model_loaded(&mut f.game, c, MODEL_LOADED);
        }
        assert_eq!(hands(&w, c), row.after, "{}", row.case);
        assert_eq!(
            tree_orders(&w, c),
            vec![WeaponTrees { equip: true }; row.draws],
            "{}",
            row.case
        );
        assert!(
            w.orders(c).unwrap().commands.is_empty(),
            "{}: no command queued",
            row.case
        );
    }
}

/// When the instant re-check runs forced, the creature shall immediately raise both draws for a drawn template, drawn
/// or not, answering the host Drawn (its combat trees), and move nothing for a template not drawn. [RecheckWeaponsDrawn
/// 0x006A8580: 0x006A85B7, 0x006A85E6, 0x006A85EC]
#[test]
fn the_forced_instant_recheck_draws_a_drawn_template_again() {
    struct Row {
        case: &'static str,
        before: Hands,
        template: bool,
        answer: Recheck,
        draws: usize,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a drawn template, drawn", before: BOTH, template: true, answer: Recheck::Drawn, draws: 2 },
        Row { case: "a drawn template, sheathed", before: SHEATHED, template: true, answer: Recheck::Drawn, draws: 2 },
        Row { case: "a template not drawn, drawn", before: BOTH, template: false, answer: Recheck::Kept, draws: 0 },
        Row { case: "a template not drawn, sheathed", before: SHEATHED, template: false, answer: Recheck::Kept, draws: 0 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        arm(&mut w, c, DUAL, row.before.0, row.before.1, row.template);
        assert_eq!(recheck_instant(w.get_mut(c).unwrap(), true), row.answer, "{}", row.case);
        let after = if row.draws > 0 { BOTH } else { row.before };
        assert_eq!(hands(&w, c), after, "{}", row.case);
        assert_eq!(
            tree_orders(&w, c),
            vec![WeaponTrees { equip: true }; row.draws],
            "{}",
            row.case
        );
        assert!(w.orders(c).unwrap().commands.is_empty(), "{}", row.case);
    }
}
