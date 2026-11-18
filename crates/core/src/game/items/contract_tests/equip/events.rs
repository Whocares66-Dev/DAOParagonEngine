//! What the creature's script hears when an item goes on or comes off: EQUIP and UNEQUIP, their ints, when they are not
//! raised, and the hands a two-hander or an off-hand item puts out.

use super::{ACTIVE, AMMO, Bench, EQUIP, KEPT, MAIN, OFF_HAND, PUT_OUT, SET_1, UNEQUIP};
use crate::game::items::EQUIP_EVENT_FLAG;

/// A case of [`an_equip_tells_the_creature_the_slot_and_the_interface_bit`]: the global flags set, the slot, int 1 heard.
struct Told {
    case: &'static str,
    flags: u32,
    slot: i32,
    interface: i32,
}

impl Told {
    const fn new(case: &'static str, flags: u32, slot: i32, interface: i32) -> Self {
        Self {
            case,
            flags,
            slot,
            interface,
        }
    }
}

/// When an item goes into a slot of the active set, the creature shall immediately raise EQUIP with itself as the
/// creator, the item as object 0, the slot as int 0 and bit 7 of the global inventory flags as int 1. [`OnItemEquipped`
/// 0x006C16E0, 0x006C18D2 to 0x006C196F, the creator at +0x24 of the event]
#[test]
fn an_equip_tells_the_creature_the_slot_and_the_interface_bit() {
    for r in [
        Told::new("a script's equip", 0, OFF_HAND, 0),
        Told::new("an equip with bit 7 set", EQUIP_EVENT_FLAG, MAIN, 1),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let sword = b.loose("sword");
        b.w.inventory_flags |= r.flags;
        assert!(b.equip(c, sword, r.slot, ACTIVE), "{}", r.case);
        let heard = b.heard();
        let equips: Vec<_> = heard.iter().filter(|h| h.event == EQUIP).collect();
        assert_eq!(equips.len(), 1, "{}", r.case);
        assert_eq!(
            (equips[0].creator, equips[0].int0, equips[0].int1, equips[0].object),
            (c, r.slot, r.interface, sword),
            "{}",
            r.case
        );
    }
}

/// When an item comes off a slot of the active set, the creature shall immediately raise UNEQUIP with itself as the
/// creator, the item as object 0 and the slot as int 0, int 1 left 0 whatever the global flags hold. [`OnItemUnequipped`
/// 0x006C19F0, 0x006C1B2D to 0x006C1B7D]
#[test]
fn an_unequip_tells_the_creature_the_slot_alone() {
    let mut b = Bench::new();
    let c = b.stranger();
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, OFF_HAND, ACTIVE));
    b.heard();
    b.w.inventory_flags |= EQUIP_EVENT_FLAG;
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

/// A case of [`no_event_is_raised_switched_off_or_for_made_ammunition`]: EQUIP or UNEQUIP, and how it is kept.
struct Silent {
    case: &'static str,
    kind: i32,
    how: Silence,
}

impl Silent {
    const fn new(case: &'static str, kind: i32, how: Silence) -> Self {
        Self { case, kind, how }
    }
}

/// If the creature has the event switched off or the item is made ammunition, then the creature shall never raise EQUIP or
/// UNEQUIP for it. [`OnItemEquipped` 0x006C16E0 at 0x006C18B1 and 0x006C18C5, `OnItemUnequipped` 0x006C19F0 at 0x006C1ADE and
/// 0x006C1AF2]
#[test]
fn no_event_is_raised_switched_off_or_for_made_ammunition() {
    use Silence::{MadeAmmunition, SwitchedOff};
    for r in [
        Silent::new("EQUIP switched off", EQUIP, SwitchedOff),
        Silent::new("EQUIP of made ammunition", EQUIP, MadeAmmunition),
        Silent::new("UNEQUIP switched off", UNEQUIP, SwitchedOff),
        Silent::new("UNEQUIP of made ammunition", UNEQUIP, MadeAmmunition),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let (item, slot) = match r.how {
            SwitchedOff => (b.loose("sword"), MAIN),
            MadeAmmunition => {
                let arrows = b.loose("arrows");
                b.data(arrows).made = true;
                (arrows, AMMO)
            }
        };
        let worn = r.kind == UNEQUIP;
        if worn {
            assert!(b.equip(c, item, slot, ACTIVE), "{}", r.case);
        }
        b.heard();
        b.w.set_event_enabled(c, r.kind, false);
        if worn {
            assert!(b.unequip(c, item), "{}", r.case);
        } else {
            assert!(b.equip(c, item, slot, ACTIVE), "{}", r.case);
            assert_eq!(b.slot(c, slot), Some(item), "{}: still equipped", r.case);
        }
        assert!(b.heard().iter().all(|h| h.event != r.kind), "{}", r.case);
    }
}

/// When a two-handed item is equipped in the main hand of the active set, the creature shall immediately unequip the off hand's
/// item, its UNEQUIP before the EQUIP. [`OnItemEquipped` 0x006C16E0, `CCCreature::Unequip` called at 0x006C174E]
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

/// A case of [`an_off_hand_item_unequips_a_two_handed_main_hand_only`]: the main hand's item, whether it is kept.
struct MainHand {
    case: &'static str,
    main: &'static str,
    kept: bool,
}

impl MainHand {
    const fn new(case: &'static str, main: &'static str, kept: bool) -> Self {
        Self { case, main, kept }
    }
}

/// When an item is put in the off hand of the active set, the creature shall immediately unequip a two-handed main hand and
/// leave a one-handed one. [`OnItemEquipped` 0x006C16E0, 0x006C175C to 0x006C17A1]
#[test]
fn an_off_hand_item_unequips_a_two_handed_main_hand_only() {
    for r in [
        MainHand::new("a two-hander", "greatsword", PUT_OUT),
        MainHand::new("a one-hander", "sword", KEPT),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let (held, off) = (b.loose(r.main), b.loose("shield"));
        assert!(b.equip(c, held, MAIN, ACTIVE));
        assert!(b.equip(c, off, OFF_HAND, ACTIVE), "{}", r.case);
        assert_eq!(b.slot(c, MAIN).is_none(), !r.kept, "{}", r.case);
        assert_eq!(b.in_pack(c, held), !r.kept, "{}", r.case);
        assert_eq!(b.slot(c, OFF_HAND), Some(off), "{}", r.case);
    }
}

/// When a two-hander is equipped into a set that is not active, the creature shall immediately unequip nothing and raise no
/// EQUIP. [`Equipment::OnItemAdded` 0x00797D10 runs the on-equip for the active set alone]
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
