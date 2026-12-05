//! The weapon style a creature has from its hands, and when it is chosen again: at an equip, a load, an unequip, and a rebuild of
//! a changed appearance.

use super::*;
use crate::game::combat::combat_data::WeaponSet;
use crate::scripting::commands::names::GET_WEAPON_STYLE;

/// The weapon in each hand (a template, none for an empty hand), the style chosen and the weapon set record (none where the
/// record is not asked).
struct Hands {
    case: &'static str,
    main: Option<&'static str>,
    off: Option<&'static str>,
    style: i32,
    record: Option<i32>,
}

const fn hands(
    case: &'static str,
    main: Option<&'static str>,
    off: Option<&'static str>,
    style: i32,
    record: Option<i32>,
) -> Hands {
    Hands {
        case,
        main,
        off,
        style,
        record,
    }
}

const HANDS: [Hands; 7] = [
    hands("unarmed", None, None, 0, None),
    hands("a longsword", Some("sword"), None, 1, Some(0)),
    hands("sword and shield", Some("sword"), Some("shield"), 1, Some(1)),
    hands("two swords", Some("sword"), Some("sword"), 2, Some(3)),
    hands("a greatsword", Some("greatsword"), None, 3, None),
    hands("a bow", Some("bow"), None, 0, None),
    hands("an off-hand sword alone", None, Some("sword"), 0, None),
];

/// When a creature equips a weapon, the creature shall immediately choose its weapon style from its hands: 1 for one
/// weapon, 2 for two, 3 for a two-hander, else 0. [`CCCreature::OnItemEquipped` 0x006C16E0; `RefreshWeaponStyleTrees`
/// 0x006B8D40]
#[test]
fn a_creatures_weapon_style_follows_its_hands() {
    for Hands {
        case,
        main,
        off,
        style,
        record,
    } in HANDS
    {
        let mut g = Bench::new();
        let c = g.stranger();
        for (resref, slot) in [(main, MAIN), (off, OFF_HAND)] {
            if let Some(resref) = resref {
                let item = g.loose(resref);
                assert!(g.equip_item(c, item, slot, -1), "{case}");
            }
        }
        assert_eq!(g.call(c, GET_WEAPON_STYLE, &[O(c)]), [I(style)], "{case}");
        if let Some(id) = record {
            assert_eq!(
                crate::test_support::creature_data(g.w.get(c).unwrap())
                    .combat
                    .weapon_set()
                    .id(),
                id,
                "{case}: the record"
            );
        }
    }
}

/// When a creature whose appearance has no humanoid combat tree equips a weapon, the creature shall keep the weapon style
/// it had. [`CCCreature::RefreshWeaponStyleTrees` 0x006B8D40]
#[test]
fn a_creature_that_is_no_humanoid_keeps_its_style() {
    let mut g = Bench::new();
    let c = g.stranger();
    let great = g.loose("greatsword");
    assert!(g.equip_item(c, great, MAIN, -1));
    assert_eq!(weapon_style_of(&mut g, c), 3);
    g.w.model_state_mut(c).unwrap().appearance = DRAGON;
    let sword = g.loose("sword");
    assert!(g.equip_item(c, sword, MAIN, -1));
    assert_eq!(weapon_style_of(&mut g, c), 3);
}

/// A saved sword's slot and set, and the style the creature has after it is put back.
struct Restored {
    case: &'static str,
    slot: i32,
    set: i32,
    style: i32,
}

const fn restored(case: &'static str, slot: i32, set: i32, style: i32) -> Restored {
    Restored { case, slot, set, style }
}

/// The weapon set a creature starts in.
const ACTIVE_SET: i32 = 0;
const STOWED_SET: i32 = 1;

/// In this order: each puts one more sword back on the same creature.
const RESTORED: [Restored; 3] = [
    restored("a stowed set", MAIN, STOWED_SET, 0),
    restored("the active set's main hand", MAIN, ACTIVE_SET, 1),
    restored("the active set's off hand", OFF_HAND, ACTIVE_SET, 2),
];

/// When a saved item is put back in a slot of the active weapon set, the creature shall immediately choose its weapon
/// style as the item's on-equip does; an item of a stowed set runs none. [`Equipment` load 0x00797F70;
/// `CCCreature::OnItemEquipped` 0x006C16E0]
#[test]
fn a_load_works_the_style_out_as_the_on_equip_of_the_active_sets_items() {
    let mut g = Bench::new();
    let c = g.stranger();
    let saved = SavedItem {
        resref: "sword".into(),
        stack: 1,
        ..Default::default()
    };
    for Restored { case, slot, set, style } in RESTORED {
        g.with(|f| crate::game::items::saved::restore_item(&mut f.game, c, &saved, Holding::Slot { slot, set }));
        assert_eq!(weapon_style_of(&mut g, c), style, "{case}");
    }
}

/// Whether a creature is dead and whether its body bag holds an item, and the style it has after its sword is unequipped.
struct Corpse {
    case: &'static str,
    dead: bool,
    loot: bool,
    style: i32,
}

const fn corpse(case: &'static str, dead: bool, loot: bool, style: i32) -> Corpse {
    Corpse {
        case,
        dead,
        loot,
        style,
    }
}

const DEAD: bool = true;
const ALIVE: bool = false;
const LOOT: bool = true;
const EMPTY_BAG: bool = false;

const CORPSES: [Corpse; 3] = [
    corpse("dead, an empty bag", DEAD, EMPTY_BAG, 0),
    corpse("dead, loot in the bag", DEAD, LOOT, 1),
    corpse("alive, loot in the bag", ALIVE, LOOT, 0),
];

/// When a creature unequips its sword, the creature shall immediately choose its weapon style again unless it is dead
/// with an item in its body bag. [`CCCreature::OnItemUnequipped` 0x006C19F0 at 0x006C1A6F; 0x006AB100]
#[test]
fn a_corpse_with_loot_in_its_bag_keeps_its_style_through_an_unequip() {
    for Corpse {
        case,
        dead,
        loot,
        style,
    } in CORPSES
    {
        let mut g = Bench::new();
        let c = g.stranger();
        let bag = g.chest();
        let sword = g.loose("sword");
        g.data(sword).droppable = false;
        assert!(g.equip_item(c, sword, MAIN, -1));
        assert_eq!(weapon_style_of(&mut g, c), 1, "{case}: fixture");
        g.w.set_dead_for_test(c, dead);
        crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap())
            .corpse
            .body_bag = Some(bag);
        if loot {
            g.create("robe", bag, 1);
        }
        assert_eq!(g.call(c, UNEQUIP_ITEM, &[O(c), O(sword)]), [I(1)], "{case}");
        assert_eq!(weapon_style_of(&mut g, c), style, "{case}");
    }
}

/// The creature's appearance row, the change, and whether its style is chosen again (the sword's 1) or left stale (0).
struct Restyle {
    case: &'static str,
    from: i32,
    change: Change,
    chosen: bool,
}

const fn restyle(case: &'static str, from: i32, change: Change, chosen: bool) -> Restyle {
    Restyle {
        case,
        from,
        change,
        chosen,
    }
}

const CHOSEN: bool = true;
const STALE: bool = false;
const RESTYLES: [Restyle; 10] = [
    restyle("a humanoid row", DRAGON, Change::AppearanceRow(OTHER_HUMANOID), CHOSEN),
    restyle("the row it has", HUMANOID, Change::AppearanceRow(HUMANOID), STALE),
    restyle("a new gender", HUMANOID, Change::Gender(NEW_GENDER), CHOSEN),
    restyle("a new race", HUMANOID, Change::Race(NEW_RACE), STALE),
    restyle("a worn item's heraldry", HUMANOID, Change::WornHeraldry, STALE),
    restyle("a worn item's material", HUMANOID, Change::WornMaterial, STALE),
    restyle("a spare item's heraldry", HUMANOID, Change::SpareHeraldry, STALE),
    restyle("a changed rebuild", HUMANOID, Change::RebuildChanged, CHOSEN),
    restyle("a changed dragon", DRAGON, Change::RebuildChanged, STALE),
    restyle("an unchanged rebuild", HUMANOID, Change::RebuildUnchanged, STALE),
];

/// When a creature's appearance is changed, the creature shall immediately choose its weapon style again if it is a
/// humanoid; a rebuild with the appearance as it is does not. [`CCCreature::SetAppearance` 0x006C1400 over `BuildModel`
/// 0x006BDC70: `RefreshWeaponStyleTrees` 0x006B8D40 at 0x006BE1F8, inside the changed branch 0x006BE004, jumped past at
/// 0x006BE008]
#[test]
fn only_a_changed_appearance_works_the_style_out_again() {
    for Restyle {
        case,
        from,
        change,
        chosen,
    } in RESTYLES
    {
        let mut g = Bench::new();
        g.data.strings.insert(
            (crate::TABLE_APPEARANCE, "combatmodeltree".into(), OTHER_HUMANOID),
            "combat_humanoid.anb".into(),
        );
        let (c, sword) = built(&mut g);
        g.w.model_state_mut(c).unwrap().appearance = from;
        crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap())
            .combat
            .set_weapon_set(WeaponSet::None);
        make_change(&mut g, c, sword, change);
        let style = crate::test_support::creature_data(g.w.get(c).unwrap())
            .combat
            .weapon_style()
            .number();
        assert_eq!(style, i32::from(chosen), "{case}");
    }
}
