//! What the creature's script hears when an item goes on or comes off: EQUIP and UNEQUIP, their ints, when they are not
//! raised, and the hands a two-hander or an off-hand item puts out.

use super::{ACTIVE, AMMO, Bench, EQUIP, KEPT, MAIN, OFF_HAND, PUT_OUT, SET_1, UNEQUIP};
use crate::game::items::EQUIP_EVENT_FLAG;

/// When an item goes into a slot of the active set, the creature shall immediately raise EQUIP with itself as the
/// creator, the item as object 0, the slot as int 0 and bit 7 of the global inventory flags as int 1. [`OnItemEquipped`
/// 0x006C16E0, 0x006C18D2 to 0x006C196F, the creator at +0x24 of the event]
#[test]
fn an_equip_tells_the_creature_the_slot_and_the_interface_bit() {
    for (case, flags, slot, interface) in [
        ("a script's equip", 0, OFF_HAND, 0),
        ("an equip with bit 7 set", EQUIP_EVENT_FLAG, MAIN, 1),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let sword = b.loose("sword");
        b.w.inventory_flags_mut().0 |= flags;
        assert!(b.equip(c, sword, slot, ACTIVE), "{case}");
        let heard = b.heard();
        let equips: Vec<_> = heard.iter().filter(|h| h.event == EQUIP).collect();
        assert_eq!(equips.len(), 1, "{case}");
        assert_eq!(
            (equips[0].creator, equips[0].int0, equips[0].int1, equips[0].object),
            (c, slot, interface, sword),
            "{case}"
        );
    }
}

/// When an item comes off a slot of the active set, the creature shall immediately raise UNEQUIP with itself as the
/// creator, the item as object 0 and the slot as int 0, int 1 left 0 whatever the global flags hold.
/// [`OnItemUnequipped` 0x006C19F0, 0x006C1B2D to 0x006C1B7D]
#[test]
fn an_unequip_tells_the_creature_the_slot_alone() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, OFF_HAND, ACTIVE));
    b.heard();
    b.w.inventory_flags_mut().0 |= EQUIP_EVENT_FLAG;
    assert!(b.unequip(c, sword));
    let heard = b.heard();
    let unequips: Vec<_> = heard.iter().filter(|h| h.event == UNEQUIP).collect();
    assert_eq!(unequips.len(), 1);
    assert_eq!(
        (
            unequips[0].creator,
            unequips[0].int0,
            unequips[0].int1,
            unequips[0].object
        ),
        (c, OFF_HAND, 0, sword)
    );
}

/// How the event is kept from the creature.
enum Silence {
    SwitchedOff,
    MadeAmmunition,
}

/// If the creature has the event switched off or the item is made ammunition, then the creature shall never raise EQUIP
/// or UNEQUIP for it. [`OnItemEquipped` 0x006C16E0 at 0x006C18B1 and 0x006C18C5, `OnItemUnequipped` 0x006C19F0 at
/// 0x006C1ADE and 0x006C1AF2]
#[test]
fn no_event_is_raised_switched_off_or_for_made_ammunition() {
    use Silence::{MadeAmmunition, SwitchedOff};
    for (case, kind, how) in [
        ("EQUIP switched off", EQUIP, SwitchedOff),
        ("EQUIP of made ammunition", EQUIP, MadeAmmunition),
        ("UNEQUIP switched off", UNEQUIP, SwitchedOff),
        ("UNEQUIP of made ammunition", UNEQUIP, MadeAmmunition),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let (item, slot) = match how {
            SwitchedOff => (b.loose("sword"), MAIN),
            MadeAmmunition => {
                let arrows = b.loose("arrows");
                b.data(arrows).made = true;
                (arrows, AMMO)
            }
        };
        let worn = kind == UNEQUIP;
        if worn {
            assert!(b.equip(c, item, slot, ACTIVE), "{case}");
        }
        b.heard();
        b.w.set_event_enabled(c, kind, false);
        if worn {
            assert!(b.unequip(c, item), "{case}");
        } else {
            assert!(b.equip(c, item, slot, ACTIVE), "{case}");
            assert_eq!(b.slot(c, slot), Some(item), "{case}: still equipped");
        }
        assert!(b.heard().iter().all(|h| h.event != kind), "{case}");
    }
}

/// When a two-handed item is equipped in the main hand of the active set, the creature shall immediately unequip the
/// off hand's item, its UNEQUIP before the EQUIP. [`OnItemEquipped` 0x006C16E0, `CCCreature::Unequip` called at
/// 0x006C174E]
#[test]
fn a_two_hander_unequips_the_off_hand_before_its_equip() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [shield, great] = [b.loose("shield"), b.loose("greatsword")];
    assert!(b.equip(c, shield, OFF_HAND, ACTIVE));
    b.heard();
    assert!(b.equip(c, great, MAIN, ACTIVE));
    assert_eq!(b.told(), [(UNEQUIP, OFF_HAND, shield), (EQUIP, MAIN, great)]);
    assert_eq!((b.slot(c, MAIN), b.slot(c, OFF_HAND)), (Some(great), None));
    assert!(b.in_pack(c, shield));
}

/// When an item is put in the off hand of the active set, the creature shall immediately unequip a two-handed main hand
/// and leave a one-handed one. [`OnItemEquipped` 0x006C16E0, 0x006C175C to 0x006C17A1]
#[test]
fn an_off_hand_item_unequips_a_two_handed_main_hand_only() {
    for (case, main, kept) in [("a two-hander", "greatsword", PUT_OUT), ("a one-hander", "sword", KEPT)] {
        let mut b = Bench::new();
        let c = b.stranger();
        let (held, off) = (b.loose(main), b.loose("shield"));
        assert!(b.equip(c, held, MAIN, ACTIVE));
        assert!(b.equip(c, off, OFF_HAND, ACTIVE), "{case}");
        assert_eq!(b.slot(c, MAIN).is_none(), !kept, "{case}");
        assert_eq!(b.in_pack(c, held), !kept, "{case}");
        assert_eq!(b.slot(c, OFF_HAND), Some(off), "{case}");
    }
}

/// When a two-hander is equipped into a set that is not active, the creature shall immediately unequip nothing and
/// raise no EQUIP. [`Equipment::OnItemAdded` 0x00797D10 runs the on-equip for the active set alone]
#[test]
fn a_stowed_sets_two_hander_unequips_nothing() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [worn, stowed, great] = [b.loose("shield"), b.loose("shield"), b.loose("greatsword")];
    assert!(b.equip(c, worn, OFF_HAND, ACTIVE) && b.equip(c, stowed, OFF_HAND, SET_1));
    b.heard();
    assert!(b.equip(c, great, MAIN, SET_1));
    assert_eq!(
        (b.stowed(c, SET_1, MAIN), b.stowed(c, SET_1, OFF_HAND)),
        (Some(great), Some(stowed))
    );
    assert_eq!(b.slot(c, OFF_HAND), Some(worn));
    assert!(b.told().is_empty());
}
