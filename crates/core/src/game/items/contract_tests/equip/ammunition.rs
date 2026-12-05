//! Ammunition: the step every equip of ammunition runs on the hands, what a launcher makes and what leaves with it, what a
//! shot spends, and the projectile the weapon gives (`CCCreature::Equip` 0x006BC7F0, `Equipment::OnItemAdded` 0x00797D10,
//! `Equipment::OnItemRemoved` 0x00797E20, `MakeAmmunition` 0x006A0750, `DestroyMadeAmmo` 0x006A5CD0, `ConsumeAmmunition`
//! 0x006A6740).

use super::{
    ACTIVE, AMMO, ARROWS, BOLTS, Bench, CRUST, DESTROYED, EQUIP, FINITE, INFINITE, ITEM_CRUST, KEPT, LEFT, LONGSWORD,
    MADE_AGAIN, MAIN, MISSING_WORKSHEET, NO_ITEM, NONE_ON, NOT_MADE, OFF_HAND, PROJECTILE_OVERRIDE, PUT_OUT, REAL_ON,
    SET_0, SET_1, SHORTBOW, UNEQUIP, WORKSHEET, watch_ops,
};
use crate::game::items::{BITM_BASE, ItemTemplate, NO_AMMO};
use crate::scripting::commands::names::REMOVE_ITEM;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::Object as O;
use crate::world::state::object::ObjectType;

/// A case of [`real_ammunition_asks_the_main_hand_before_it_goes_on`]: what the hands hold (a resref, or [`NO_ITEM`]), the
/// ammunition equipped, and whether the main hand and the off hand are kept.
struct Hands {
    case: &'static str,
    main: &'static str,
    off: &'static str,
    ammo: &'static str,
    main_kept: bool,
    off_kept: bool,
}

impl Hands {
    const fn new(
        case: &'static str,
        main: &'static str,
        off: &'static str,
        ammo: &'static str,
        main_kept: bool,
        off_kept: bool,
    ) -> Self {
        Self {
            case,
            main,
            off,
            ammo,
            main_kept,
            off_kept,
        }
    }
}

/// When real ammunition is equipped, the creature shall immediately take off the main hand, then the off hand, unless the
/// main hand's item shoots it or the main hand is empty. [`CCCreature::Equip` 0x006BC7F0, the ammunition step at
/// 0x006BC8B3 to 0x006BC957]
#[test]
fn real_ammunition_asks_the_main_hand_before_it_goes_on() {
    let cases = [
        Hands::new("ammunition it shoots", "bow", NO_ITEM, "arrows", KEPT, KEPT),
        Hands::new("bolts for a crossbow", "crossbow", NO_ITEM, "bolts", KEPT, KEPT),
        Hands::new("ammunition it does not", "crossbow", NO_ITEM, "arrows", PUT_OUT, KEPT),
        Hands::new("a sword shoots nothing", "sword", "shield", "arrows", PUT_OUT, PUT_OUT),
        Hands::new("no main hand", NO_ITEM, "shield", "arrows", KEPT, KEPT),
    ];
    for r in cases {
        let mut b = Bench::new();
        let c = b.stranger();
        let held = [(r.main, MAIN), (r.off, OFF_HAND)].map(|(resref, slot)| {
            (!resref.is_empty()).then(|| {
                let item = b.loose(resref);
                assert!(b.equip(c, item, slot, ACTIVE), "{}", r.case);
                item
            })
        });
        let made = b.slot(c, AMMO);
        let real = b.loose(r.ammo);
        assert!(b.equip(c, real, AMMO, ACTIVE), "{}", r.case);
        assert_eq!(b.slot(c, AMMO), Some(real), "{}", r.case);
        for ((item, slot), kept) in held.into_iter().zip([MAIN, OFF_HAND]).zip([r.main_kept, r.off_kept]) {
            let Some(item) = item else { continue };
            assert_eq!(b.slot(c, slot), kept.then_some(item), "{}", r.case);
            assert_eq!(b.in_pack(c, item), !kept, "{}", r.case);
        }
        if let Some(made) = made {
            assert!(b.gone(made), "{}: the launcher's made ammunition is destroyed", r.case);
        }
    }
}

/// When ammunition is equipped into a slot that refuses it, the creature shall immediately take off the main hand and destroy
/// its made ammunition, the equip answering not equipped. [`CCCreature::Equip` 0x006BC87F before 0x006BC995, 0x006BCA49]
#[test]
fn the_ammunition_step_runs_before_the_slot_is_asked() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    assert!(b.equip(c, bow, MAIN, ACTIVE));
    let made = b.slot(c, AMMO).unwrap();
    let bolts = b.loose("bolts");
    assert!(!b.equip(c, bolts, MAIN, ACTIVE), "bolts do not go in the main hand");
    assert_eq!(b.slot(c, MAIN), None);
    assert!(b.in_pack(c, bow) && b.gone(made));
}

/// When real ammunition is equipped over real ammunition of its own kind, the creature shall immediately keep the one in the slot
/// and merge the new into it. [`CCCreature::Equip` 0x006BC7F0, `ItemLocation::Add` 0x00762240 at 0x0076233E]
#[test]
fn real_ammunition_merges_into_the_same_ammunition_in_the_slot() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [arrows, more] = [b.loose("arrows"), b.loose("arrows")];
    assert!(b.equip(c, arrows, AMMO, ACTIVE) && b.equip(c, more, AMMO, ACTIVE));
    assert_eq!((b.slot(c, AMMO), b.data(arrows).stack), (Some(arrows), 2));
    assert!(b.gone(more));
}

/// A case of [`a_melee_weapon_or_shield_takes_off_the_real_ammunition_after_its_own_equip`]: what is equipped, its slot, and
/// whether real ammunition is on first.
struct Melee {
    case: &'static str,
    resref: &'static str,
    slot: i32,
    real: bool,
}

impl Melee {
    const fn new(case: &'static str, resref: &'static str, slot: i32, real: bool) -> Self {
        Self {
            case,
            resref,
            slot,
            real,
        }
    }
}

/// When a melee weapon or a shield is equipped, the creature shall immediately unequip the set's real ammunition after the
/// item's own EQUIP, leaving a staff's made ammunition. [`CCCreature::Equip` 0x006BCAC6, 0x006BCAB8, 0x006BCAD4, 0x006BCB26]
#[test]
fn a_melee_weapon_or_shield_takes_off_the_real_ammunition_after_its_own_equip() {
    for r in [
        Melee::new("a sword", "sword", MAIN, REAL_ON),
        Melee::new("a shield", "shield", OFF_HAND, REAL_ON),
        Melee::new("a staff", "staff", MAIN, NONE_ON),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let arrows = b.loose("arrows");
        if r.real {
            assert!(b.equip(c, arrows, AMMO, ACTIVE));
        }
        b.heard();
        let item = b.loose(r.resref);
        assert!(b.equip(c, item, r.slot, ACTIVE), "{}", r.case);
        if r.real {
            assert_eq!(b.slot(c, AMMO), None, "{}", r.case);
            assert!(b.in_pack(c, arrows), "{}", r.case);
            assert_eq!(
                b.told(),
                [(EQUIP, r.slot, item), (UNEQUIP, AMMO, arrows)],
                "{}: UNEQUIP after EQUIP",
                r.case
            );
        } else {
            let bolt = b.slot(c, AMMO).expect("the staff's own made bolt");
            assert!(b.is_made(bolt), "{}", r.case);
        }
    }
}

/// What a launcher finds in the ammunition slot when it is equipped.
enum Before {
    Nothing,
    SameKind,
    OtherKind,
    OtherKindWhereTheMadeAreRefused,
}

/// What the ammunition slot of the launcher's set ends with: nothing, ammunition the launcher made, or ammunition that was
/// there (a base item row).
enum Ends {
    Nothing,
    Made(i32),
    Real(i32),
}

/// A case of [`a_launcher_makes_the_ammunition_of_its_kind`]: the launcher, the set it goes to, what its ammunition slot held,
/// and what that set's ammunition slot ends with.
struct Launcher {
    case: &'static str,
    resref: &'static str,
    set: i32,
    before: Before,
    ends: Ends,
}

impl Launcher {
    const fn new(case: &'static str, resref: &'static str, set: i32, before: Before, ends: Ends) -> Self {
        Self {
            case,
            resref,
            set,
            before,
            ends,
        }
    }
}

/// When a launcher is added to a set, the equipment shall immediately make ammunition of the launcher's Ammo base item in that
/// set's ammunition slot unless that slot already holds it. [`Equipment::OnItemAdded` 0x00797D10, `MakeAmmunition` 0x006A0750]
#[test]
fn a_launcher_makes_the_ammunition_of_its_kind() {
    use Before::{Nothing, OtherKind, OtherKindWhereTheMadeAreRefused as Refused, SameKind};
    let cases = [
        Launcher::new("a bow, active set", "bow", ACTIVE, Nothing, Ends::Made(ARROWS)),
        Launcher::new("a bow, stowed set", "bow", SET_1, Nothing, Ends::Made(ARROWS)),
        Launcher::new("a sword has no ammunition", "sword", ACTIVE, Nothing, Ends::Nothing),
        Launcher::new("real arrows are kept", "bow", ACTIVE, SameKind, Ends::Real(ARROWS)),
        Launcher::new("other kind replaced", "bow", ACTIVE, OtherKind, Ends::Made(ARROWS)),
        Launcher::new("a refusing slot keeps", "bow", ACTIVE, Refused, Ends::Real(BOLTS)),
    ];
    for r in cases {
        let mut b = Bench::new();
        if matches!(r.before, Refused) {
            b.data
                .strings
                .insert((BITM_BASE, "defaultresource".into(), ARROWS), "broken_arrows".into());
            b.data.items.insert(
                "broken_arrows".into(),
                ItemTemplate {
                    base_item: ARROWS,
                    stack: 1,
                    damaged: true,
                    tag: "broken_arrows".into(),
                    ability: -1,
                    ..Default::default()
                },
            );
        }
        let c = b.stranger();
        let old = match r.before {
            Nothing => None,
            SameKind => Some(b.loose("arrows")),
            OtherKind | Refused => Some(b.loose("bolts")),
        };
        if let Some(old) = old {
            assert!(b.equip(c, old, AMMO, ACTIVE), "{}", r.case);
        }
        let launcher = b.loose(r.resref);
        b.heard();
        assert!(b.equip(c, launcher, MAIN, r.set), "{}", r.case);
        let stowed = r.set == SET_1;
        let ammo = if stowed {
            b.stowed(c, SET_1, AMMO)
        } else {
            b.slot(c, AMMO)
        };
        match r.ends {
            Ends::Nothing => assert_eq!(ammo, None, "{}", r.case),
            Ends::Made(base) | Ends::Real(base) => {
                let made = matches!(r.ends, Ends::Made(_));
                let ammo = ammo.unwrap_or_else(|| panic!("{}: no ammunition", r.case));
                assert_eq!((b.data(ammo).base_item, b.is_made(ammo)), (base, made), "{}", r.case);
                if made {
                    assert!(!b.data(ammo).droppable, "{}: a made item is not droppable", r.case);
                    let told = b.told();
                    assert!(
                        told.iter().all(|t| t.2 != ammo),
                        "{}: no event for made ammunition",
                        r.case
                    );
                }
            }
        }
        if matches!(r.before, OtherKind) {
            assert!(
                b.in_pack(c, old.unwrap()),
                "{}: the replaced bolts reach the backpack",
                r.case
            );
        }
        if stowed {
            assert_eq!(b.slot(c, AMMO), None, "{}: none in the active set", r.case);
        }
    }
}

/// While the global flag 0x200 is held, the creature shall never make ammunition for a launcher added to a set.
/// [`MakeAmmunition` 0x006A0750, 0x006A0795; a weapon-set switch holds the flag]
#[test]
fn a_launcher_makes_no_ammunition_under_the_switchs_flag() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    assert!(b.with(
        |f| crate::game::items::inventory::with_flags(&mut f.game, NO_AMMO, |f| crate::game::items::equipment::equip(
            f, c, bow, MAIN, ACTIVE
        ))
    ));
    assert_eq!(b.slot(c, AMMO), None);
}

/// When a load restores the equipment, the creature shall immediately make the ammunition of each launcher by the same step as an
/// equip, taking nothing off first. [`make_ammo` after a restore, `Equipment::OnItemAdded` 0x00797D10]
#[test]
fn a_load_makes_the_ammunition_as_an_add_does() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    b.data(bow).owner = c;
    b.w.holdings_mut(c).unwrap().equipped.insert(MAIN, bow);
    b.with(|f| crate::game::items::make_ammo(&mut f.game, c));
    let ammo = b.slot(c, AMMO).expect("arrows made for the restored bow");
    assert_eq!((b.is_made(ammo), b.data(ammo).base_item), (true, ARROWS));
}

/// When ammunition is made, the creature shall give the made item the fields of its base item's DefaultResource template, made
/// and not droppable, and equip it only where the creature may use it. [`MakeAmmunition` 0x006A0750, 0x006A0855 and 0x006A08D3]
#[test]
fn made_ammunition_takes_the_default_resource_and_asks_the_slot() {
    let template = |damaged| ItemTemplate {
        base_item: ARROWS,
        stack: 1,
        damaged,
        tag: "gen_im_arrow_tag".into(),
        ability: -1,
        ..Default::default()
    };
    for (name, damaged) in [("a usable template", false), ("a damaged template", true)] {
        let mut b = Bench::new();
        b.data
            .strings
            .insert((BITM_BASE, "defaultresource".into(), ARROWS), "gen_im_arrow".into());
        b.data.items.insert("gen_im_arrow".into(), template(damaged));
        let c = b.stranger();
        let bow = b.loose("bow");
        assert!(b.equip(c, bow, MAIN, ACTIVE), "{name}");
        if damaged {
            assert_eq!(b.slot(c, AMMO), None, "{name}: the creature cannot use damaged arrows");
            let left =
                b.w.by_tag("gen_im_arrow_tag", 0)
                    .expect("the arrows made are not destroyed");
            assert!(!b.in_pack(c, left), "{name}");
            assert_eq!(b.data(left).owner, OBJECT_INVALID, "{name}: held by no one");
        } else {
            let made = b.slot(c, AMMO).expect("arrows made");
            assert_eq!(b.w.get(made).unwrap().tag, "gen_im_arrow_tag", "{name}");
            assert!(b.is_made(made) && !b.data(made).droppable, "{name}");
        }
    }
}

/// A case of [`made_ammunition_takes_the_variation_of_the_launchers_row`]: the worksheet the launcher's base item names (None:
/// no worksheet), the launcher's variation row, and the variation the made item has (None: as a fresh item of the kind).
struct Variation {
    case: &'static str,
    worksheet: Option<i32>,
    row: i32,
    want: Option<i32>,
}

impl Variation {
    const fn new(case: &'static str, worksheet: Option<i32>, row: i32, want: Option<i32>) -> Self {
        Self {
            case,
            worksheet,
            row,
            want,
        }
    }
}

/// When ammunition is made for a launcher, the creature shall give it the DefaultAmmoVariation of the launcher's row in its
/// worksheet, 1 where the row has no cell. [`MakeAmmunition` 0x006A0750, 0x006A088D]
#[test]
fn made_ammunition_takes_the_variation_of_the_launchers_row() {
    let cases = [
        Variation::new("a row with a cell", Some(WORKSHEET), 7, Some(2)),
        Variation::new("a row with no cell", Some(WORKSHEET), 3, Some(1)),
        Variation::new("no table has the worksheet", Some(MISSING_WORKSHEET), 7, None),
    ];
    for r in cases {
        let mut b = Bench::new();
        if let Some(sheet) = r.worksheet {
            b.data
                .ints
                .insert((BITM_BASE, "variation_worksheet".into(), SHORTBOW), sheet);
        }
        b.data.ints.insert((WORKSHEET, "defaultammovariation".into(), 7), 2);
        let c = b.stranger();
        let bow = b.item_of(SHORTBOW);
        b.data(bow).variation = r.row;
        assert!(b.equip(c, bow, MAIN, ACTIVE), "{}", r.case);
        let ammo = b.slot(c, AMMO).expect("arrows made");
        let fresh = b.item_of(ARROWS);
        let fresh = b.data(fresh).variation;
        assert_eq!(b.data(ammo).variation, r.want.unwrap_or(fresh), "{}", r.case);
    }
}

/// A case of [`made_ammunition_is_destroyed_with_nothing_told`]: what is asked, the set, and whether the made ammunition of
/// set 0 and of set 1 are still there.
struct Destroy {
    case: &'static str,
    set: i32,
    flags: u32,
    set0_left: bool,
    set1_left: bool,
}

impl Destroy {
    const fn new(case: &'static str, set: i32, flags: u32, set0_left: bool, set1_left: bool) -> Self {
        Self {
            case,
            set,
            flags,
            set0_left,
            set1_left,
        }
    }
}

/// When the made ammunition of a set is destroyed, the equipment shall immediately take it out of its slot and destroy
/// it, never into the backpack and raising no UNEQUIP. [`DestroyMadeAmmo` 0x006A5CD0, 0x006A5D0E, `OnItemUnequipped`
/// 0x006C1AF9]
#[test]
fn made_ammunition_is_destroyed_with_nothing_told() {
    let cases = [
        Destroy::new("the active set's", SET_0, 0, DESTROYED, LEFT),
        Destroy::new("a stowed set's", SET_1, 0, LEFT, DESTROYED),
        Destroy::new("under the switch's flag", SET_0, NO_AMMO, LEFT, LEFT),
    ];
    for r in cases {
        let mut b = Bench::new();
        let c = b.stranger();
        let [active_bow, stowed_bow] = [b.loose("bow"), b.loose("bow")];
        assert!(b.equip(c, active_bow, MAIN, SET_0) && b.equip(c, stowed_bow, MAIN, SET_1));
        let (active, stowed) = (b.slot(c, AMMO).unwrap(), b.stowed(c, SET_1, AMMO).unwrap());
        b.heard();
        b.with(|f| {
            crate::game::items::inventory::with_flags(&mut f.game, r.flags, |f| {
                crate::game::items::equipment::destroy_made_ammo(f, c, r.set)
            })
        });
        assert_eq!(!b.gone(active), r.set0_left || r.flags == NO_AMMO, "{}", r.case);
        assert_eq!(!b.gone(stowed), r.set1_left || r.flags == NO_AMMO, "{}", r.case);
        assert!(!b.in_pack(c, active) && !b.in_pack(c, stowed), "{}", r.case);
        assert!(b.told().is_empty(), "{}: no UNEQUIP for made ammunition", r.case);
    }
}

/// When the made ammunition of a set is destroyed and the slot holds real ammunition or nothing, the equipment shall immediately
/// leave the slot and the main hand as they were, with no UNEQUIP. [`DestroyMadeAmmo` 0x006A5CD0, 0x006A5D72 and 0x006A5D63]
#[test]
fn only_made_ammunition_is_destroyed() {
    for (name, real) in [("real ammunition", true), ("an empty slot", false)] {
        let mut b = Bench::new();
        let c = b.stranger();
        let held = if real { b.loose("arrows") } else { b.loose("sword") };
        let slot = if real { AMMO } else { MAIN };
        assert!(b.equip(c, held, slot, SET_0), "{name}");
        b.heard();
        b.with(|f| crate::game::items::equipment::destroy_made_ammo(&mut f.game, c, SET_0));
        assert_eq!(b.slot(c, slot), Some(held), "{name}");
        assert!(!b.gone(held), "{name}");
        assert!(b.told().is_empty(), "{name}");
    }
}

/// What takes the launcher out of its slot.
enum Leaves {
    Removal,
    Unequip,
    DisplacedByAnEquip,
    SplitOffPart,
    /// Destroyed while worn, through the world's installed tables (`CCItem::EventHandler` 0x00753B10 removes it first).
    Destroyed,
}

/// A case of [`a_launcher_leaving_takes_its_sets_made_ammunition_with_it`]: how it leaves, the set it was in, the flags held,
/// and whether the made ammunition of that set is left.
struct Gone {
    case: &'static str,
    how: Leaves,
    set: i32,
    flags: u32,
    left: bool,
}

impl Gone {
    const fn new(case: &'static str, how: Leaves, set: i32, flags: u32, left: bool) -> Self {
        Self {
            case,
            how,
            set,
            flags,
            left,
        }
    }
}

/// When a launcher leaves a slot, the equipment shall immediately destroy the made ammunition of the set it left, not under the
/// flag 0x200; an item with no Ammo destroys none. [`Equipment::OnItemRemoved` 0x00797E20 at 0x00797EA1, `DestroyMadeAmmo` 0x006A5D0E;
/// destroyed while worn: `CCItem::EventHandler` 0x00753B10, `ForScript_RemoveItem` 0x00762100]
#[test]
fn a_launcher_leaving_takes_its_sets_made_ammunition_with_it() {
    use Leaves::{Destroyed, DisplacedByAnEquip, Removal, SplitOffPart, Unequip};
    let cases = [
        Gone::new("a removal, active set", Removal, SET_0, 0, DESTROYED),
        Gone::new("a removal, a stowed set", Removal, SET_1, 0, DESTROYED),
        Gone::new("a removal under 0x200", Removal, SET_0, NO_AMMO, LEFT),
        Gone::new("a script's unequip", Unequip, SET_0, 0, DESTROYED),
        Gone::new("an equip displaces it", DisplacedByAnEquip, SET_0, 0, DESTROYED),
        Gone::new("a part split off a stack", SplitOffPart, SET_0, 0, DESTROYED),
        Gone::new("destroyed while worn", Destroyed, SET_0, 0, DESTROYED),
    ];
    for r in cases {
        let mut b = Bench::new();
        let c = b.stranger();
        let [bow, other] = [b.loose("bow"), b.loose("bow")];
        assert!(b.equip(c, bow, MAIN, SET_0) && b.equip(c, other, MAIN, SET_1));
        let in_set = |b: &Bench, s: i32| {
            if s == SET_0 {
                b.slot(c, AMMO)
            } else {
                b.stowed(c, SET_1, AMMO)
            }
        };
        let launcher = if r.set == SET_0 { bow } else { other };
        let (own, untouched) = (in_set(&b, r.set).unwrap(), in_set(&b, 1 - r.set).unwrap());
        let replacement = b.loose("sword");
        b.heard();
        if matches!(r.how, SplitOffPart) {
            b.data(launcher).stack = 3;
        }
        if matches!(r.how, Destroyed) {
            let tables: &'static crate::game::items::contract_tests::Tables =
                Box::leak(Box::new(crate::game::items::contract_tests::Tables::new()));
            crate::test_support::install_scripts(
                &mut b.w,
                crate::game::items::contract_tests::Named::default(),
                Some(tables),
            );
            crate::game::items::remove_before_destroy(&mut b.w, launcher);
        }
        b.with(|f| {
            crate::game::items::inventory::with_flags(&mut f.game, r.flags, |f| match r.how {
                Removal => {
                    crate::game::items::inventory::take_item(f, launcher);
                }
                Unequip => {
                    crate::game::items::equipment::unequip(f, c, launcher);
                }
                DisplacedByAnEquip => {
                    crate::game::items::equipment::equip(f, c, replacement, MAIN, r.set);
                }
                SplitOffPart => {
                    crate::game::items::inventory::remove_item(f, launcher, 1);
                }
                Destroyed => {}
            })
        });
        assert_eq!(!b.gone(own), r.left, "{}", r.case);
        if matches!(r.how, SplitOffPart) {
            assert!(
                b.told().is_empty(),
                "{}: a part split off unequips nothing, the stack stays worn",
                r.case
            );
            assert_eq!(b.slot(c, MAIN), Some(launcher), "{}", r.case);
        }
        assert!(!b.gone(untouched), "{}: the other set's stays", r.case);
    }
}

/// When a launcher leaves while the slot holds real ammunition, or the item leaving has no Ammo, the equipment shall immediately
/// leave the slot's ammunition. [`Equipment::OnItemRemoved` 0x00797E20, 0x00797E96 and `DestroyMadeAmmo` 0x006A5D72]
#[test]
fn a_launcher_leaving_leaves_real_ammunition_and_an_item_with_no_ammo_leaves_none() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    let arrows = b.loose("arrows");
    assert!(b.equip(c, bow, MAIN, ACTIVE) && b.equip(c, arrows, AMMO, ACTIVE));
    b.with(|f| crate::game::items::inventory::take_item(&mut f.game, bow));
    assert_eq!(b.slot(c, AMMO), Some(arrows));

    let c = b.stranger();
    let [bow, sword] = [b.loose("bow"), b.item_of(LONGSWORD)];
    assert!(b.equip(c, bow, MAIN, ACTIVE));
    let made = b.slot(c, AMMO).unwrap();
    // The bow's hand is given to a sword as it stands, the made arrows left in their slot.
    b.data(sword).owner = c;
    b.data(bow).owner = OBJECT_INVALID;
    b.w.holdings_mut(c).unwrap().equipped.insert(MAIN, sword);
    b.with(|f| crate::game::items::inventory::take_item(&mut f.game, sword));
    assert_eq!(b.slot(c, AMMO), Some(made));
}

/// When a launcher leaves the active set, the creature's script shall hear UNEQUIP before the made ammunition is destroyed.
/// [`Equipment::OnItemRemoved` 0x00797E20: the on-unequip at 0x00797E67, then `DestroyMadeAmmo` at 0x00797EA1]
#[test]
fn the_launchers_unequip_is_heard_before_its_made_ammunition_is_destroyed() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    assert!(b.equip(c, bow, MAIN, ACTIVE));
    let ammo = b.slot(c, AMMO).unwrap();
    b.scripts.add("rec", watch_ops(ammo));
    b.printed();
    b.with(|f| crate::game::items::inventory::take_item(&mut f.game, bow));
    let printed = b.printed();
    let at = printed
        .iter()
        .position(|l| *l == UNEQUIP.to_string())
        .unwrap_or_else(|| panic!("{printed:?}"));
    assert_eq!(
        printed[at + 1],
        "1",
        "the made arrows are an object when UNEQUIP is heard"
    );
    assert!(b.gone(ammo));
}

/// When real ammunition comes off a launcher's set, the creature shall immediately make ammunition in its place; made
/// ammunition taken off is destroyed, never packed, and the unequip answers done. [`CCCreature::Unequip` 0x006B7690 at
/// 0x006B7813 and 0x006B773D]
#[test]
fn an_unequip_of_real_ammunition_makes_the_launchers_and_of_made_ammunition_destroys_it() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [bow, arrows] = [b.loose("bow"), b.loose("arrows")];
    assert!(b.equip(c, bow, MAIN, ACTIVE) && b.equip(c, arrows, AMMO, ACTIVE));
    assert!(b.unequip(c, arrows));
    let made = b.slot(c, AMMO).expect("made arrows in their place");
    assert!(b.is_made(made));
    assert!(b.unequip(c, made), "answers done");
    assert!(b.w.get(made).is_none());
    assert!(!b.in_pack(c, made) && b.slot(c, AMMO).is_none());
}

/// When real ammunition comes off and the main hand holds no launcher, the creature shall make no ammunition. [`CCCreature::Unequip`
/// 0x006B7690, the launcher's Ammo read at 0x006B7813]
#[test]
fn an_unequip_of_real_ammunition_under_no_launcher_makes_none() {
    for (name, main) in [("a sword", Some("sword")), ("no main hand", None)] {
        let mut b = Bench::new();
        let c = b.stranger();
        if let Some(resref) = main {
            let held = b.loose(resref);
            assert!(b.equip(c, held, MAIN, ACTIVE), "{name}");
        }
        let arrows = b.loose("arrows");
        assert!(b.equip(c, arrows, AMMO, ACTIVE) && b.unequip(c, arrows), "{name}");
        assert_eq!(b.slot(c, AMMO), None, "{name}");
    }
}

/// A shot fired with a given ammunition slot: the ammunition's resref (None: the launcher's made ammunition), its stack, and
/// whether it is infinite.
struct Quiver {
    case: &'static str,
    resref: Option<&'static str>,
    stack: i32,
    infinite: bool,
}

impl Quiver {
    const fn new(case: &'static str, resref: Option<&'static str>, stack: i32, infinite: bool) -> Self {
        Self {
            case,
            resref,
            stack,
            infinite,
        }
    }
}

/// When a shot is fired, the creature shall immediately spend one from the real ammunition in its slot, a stack of n
/// becoming n - 1, and none of made, infinite or projectile-less ammunition. [`CCCreature::ConsumeAmmunition` 0x006A6740,
/// 0x006A67A1 and 0x006A67D6, `ItemLocation::Remove` 0x007619E0]
#[test]
fn a_shot_spends_one_real_arrow_from_a_stack() {
    let cases = [
        Quiver::new("a stack of five", Some("arrows"), 5, FINITE),
        Quiver::new("a stack the launcher made", None, 1, FINITE),
        Quiver::new("an infinite stack", Some("arrows"), 1, INFINITE),
        Quiver::new("bolts with no Projectile", Some("bolts"), 1, FINITE),
    ];
    for r in cases {
        let mut b = Bench::new();
        b.data.ints.remove(&(BITM_BASE, "projectile".into(), BOLTS));
        let c = b.stranger();
        let bow = b.loose("bow");
        assert!(b.equip(c, bow, MAIN, ACTIVE));
        let slot = match r.resref {
            Some(resref) => {
                let ammo = b.loose(resref);
                b.data(ammo).stack = r.stack;
                b.data(ammo).props.infinite = r.infinite;
                assert!(b.equip(c, ammo, AMMO, ACTIVE), "{}", r.case);
                ammo
            }
            None => b.slot(c, AMMO).unwrap(),
        };
        let before = b.data(slot).stack;
        b.with(|f| crate::game::items::equipment::shot_fired(&mut f.game, c));
        assert_eq!(b.slot(c, AMMO), Some(slot), "{}", r.case);
        let spent = i32::from(r.resref == Some("arrows") && !r.infinite);
        assert_eq!(b.data(slot).stack, before - spent, "{}", r.case);
    }
}

/// When a shot spends one arrow from a stack, the creature shall tell INVENTORY_REMOVED of the copy split off and not of the
/// stack that stays worn. [`CCCreature::ConsumeAmmunition` 0x006A6740, `CCItem::SplitOff` in `ItemLocation::Remove` 0x007619E0]
#[test]
fn a_shots_removal_names_the_split_copy() {
    let mut b = Bench::new();
    let hero = b.w.hero();
    let arrows = b.loose("arrows");
    b.data(arrows).stack = 5;
    assert!(b.equip(hero, arrows, AMMO, ACTIVE));
    crate::test_support::events(&mut b.w);
    b.with(|f| crate::game::items::equipment::shot_fired(&mut f.game, hero));
    let removed: Vec<u32> = crate::test_support::events(&mut b.w)
        .into_iter()
        .filter(|e| e.1 == crate::game::items::EVENT_INVENTORY_REMOVED)
        .map(|e| e.2)
        .collect();
    assert!(!removed.is_empty() && !removed.contains(&arrows));
    assert!(removed.iter().all(|&i| b.w.get(i).is_none()), "the copy is deleted");
}

/// What the main hand and the slot hold in a shot that spends the last arrow: the main hand's resref (None: empty), and whether
/// the launcher's ammunition is made in its place.
struct Last {
    case: &'static str,
    main: Option<&'static str>,
    made: bool,
}

impl Last {
    const fn new(case: &'static str, main: Option<&'static str>, made: bool) -> Self {
        Self { case, main, made }
    }
}

/// When a shot spends the last of a stack, the creature shall immediately delete it from the slot and, where the main hand holds a
/// launcher with an Ammo, make that ammunition in its place. [`CCCreature::ConsumeAmmunition` 0x006A6740, 0x006A680C and
/// 0x006A6882]
#[test]
fn a_shot_that_spends_the_last_arrow_makes_the_launchers_in_its_place() {
    for r in [
        Last::new("a bow", Some("bow"), MADE_AGAIN),
        Last::new("a sword", Some("sword"), NOT_MADE),
        Last::new("no main hand", None, NOT_MADE),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        if let Some(resref) = r.main {
            let held = b.loose(resref);
            assert!(b.equip(c, held, MAIN, ACTIVE), "{}", r.case);
        }
        let arrows = b.loose("arrows");
        assert!(b.equip(c, arrows, AMMO, ACTIVE), "{}", r.case);
        b.with(|f| crate::game::items::equipment::shot_fired(&mut f.game, c));
        assert!(b.w.get(arrows).is_none(), "{}", r.case);
        match b.slot(c, AMMO) {
            Some(ammo) => assert!(
                r.made && b.is_made(ammo) && b.data(ammo).base_item == ARROWS,
                "{}",
                r.case
            ),
            None => assert!(!r.made, "{}", r.case),
        }
    }
}

/// When a shot is fired with the ammunition slot empty, the creature shall make nothing, a launcher in the main hand
/// notwithstanding. [`CCCreature::ConsumeAmmunition` 0x006A6740, 0x006A678E]
#[test]
fn a_shot_into_an_empty_slot_makes_nothing() {
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    assert!(b.equip(c, bow, MAIN, ACTIVE));
    let made = b.slot(c, AMMO).unwrap();
    assert!(b.unequip(c, made));
    b.with(|f| crate::game::items::equipment::shot_fired(&mut f.game, c));
    assert_eq!(b.slot(c, AMMO), None);
}

/// A case of [`the_weapons_projectile_is_its_ammunitions`]: the main hand's resref, the projectile row asked.
struct Shoots {
    case: &'static str,
    resref: &'static str,
    want: Option<i32>,
}

impl Shoots {
    const fn new(case: &'static str, resref: &'static str, want: Option<i32>) -> Self {
        Self { case, resref, want }
    }
}

/// When the weapon's projectile is asked, the creature shall answer the Projectile of the ammunition in its slot, the main hand
/// launcher's own row never read, and none with no ammunition. [`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60, the
/// Projectile read at 0x006B6FF1 to 0x006B709B] Open item E2 (the ability's Flags bit 0) is not asserted here.
#[test]
fn the_weapons_projectile_is_its_ammunitions() {
    for r in [
        Shoots::new("a shortbow's arrows", "bow", Some(1)),
        Shoots::new("a crossbow's bolts", "crossbow", Some(2)),
        Shoots::new("a staff's own bolt", "staff", Some(6)),
        Shoots::new("a sword shoots nothing", "sword", None),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let held = b.loose(r.resref);
        assert!(b.equip(c, held, MAIN, ACTIVE), "{}", r.case);
        assert_eq!(
            b.with(|f| crate::game::items::equipment::weapon_projectile(f.game.world, f.game.tables(), c)),
            r.want,
            "{}",
            r.case
        );
    }
}

/// When a script removes made ammunition from its holder, the item script commands shall leave it where it is, not destroyed.
/// [`ScriptCommand::RemoveItem` 0x0066C400, the made-ammunition test at 0x0066C496]
#[test]
fn a_script_removal_leaves_made_ammunition() {
    let mut b = Bench::new();
    let chest =
        b.w.add(ObjectType::Placeable, "chest", "chest", b.area, crate::math::Vec3::ZERO);
    let arrows = b.create("arrows", chest, 1);
    b.data(arrows).made = true;
    b.call(chest, REMOVE_ITEM, &[O(arrows)]);
    assert_eq!(b.w.holdings(chest).unwrap().inventory, [arrows]);
    assert!(!b.gone(arrows));
}

/// What the main hand's launcher carries for the projectile (its PROJECTILE_OVERRIDE, 0 for none), and the row asked.
struct Override {
    case: &'static str,
    value: i32,
    want: Option<i32>,
}

impl Override {
    const fn new(case: &'static str, value: i32, want: Option<i32>) -> Self {
        Self { case, value, want }
    }
}

/// When the weapon's projectile is asked, the creature shall answer the main-hand launcher's PROJECTILE_OVERRIDE where it is not
/// 0, else the ammunition's, and none with no ammunition. [`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60, the override
/// local and the ammunition's ITEM_CRUST at 0x006B7101] Open item E2 (the ability's Flags bit 0) is not asserted here.
#[test]
fn a_projectile_override_wins_over_the_ammunitions_and_needs_ammunition() {
    for r in [
        Override::new("an override of 3", 3, Some(3)),
        Override::new("an override of 0", 0, Some(1)),
    ] {
        let mut b = Bench::new();
        let c = b.stranger();
        let bow = b.loose("bow");
        assert!(b.equip(c, bow, MAIN, ACTIVE), "{}", r.case);
        b.w.script_state_mut(bow)
            .unwrap()
            .locals
            .ints
            .insert(PROJECTILE_OVERRIDE.into(), r.value);
        assert_eq!(
            b.with(|f| crate::game::items::equipment::weapon_projectile(f.game.world, f.game.tables(), c)),
            r.want,
            "{}",
            r.case
        );
    }
    let mut b = Bench::new();
    let c = b.stranger();
    let bow = b.loose("bow");
    assert!(b.equip(c, bow, MAIN, ACTIVE));
    let ammo = b.slot(c, AMMO).unwrap();
    b.w.script_state_mut(ammo)
        .unwrap()
        .locals
        .ints
        .insert(ITEM_CRUST.into(), CRUST);
    assert_eq!(
        b.with(|f| crate::game::items::equipment::weapon_projectile_crust(f.game.world, c)),
        CRUST
    );
    b.w.script_state_mut(bow)
        .unwrap()
        .locals
        .ints
        .insert(PROJECTILE_OVERRIDE.into(), 3);
    assert!(b.unequip(c, ammo));
    assert_eq!(
        b.with(|f| crate::game::items::equipment::weapon_projectile(f.game.world, f.game.tables(), c)),
        None,
        "no ammunition item, no projectile"
    );
}
