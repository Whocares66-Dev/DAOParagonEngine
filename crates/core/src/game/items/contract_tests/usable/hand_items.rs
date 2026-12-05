//! What a creature gives an item put in a hand slot or any slot when it is worn: the ghost and stealth effects of its hand items,
//! the appearance slot written from it.

use super::*;
use crate::animation::character::slot_of_inventory_slot;
use crate::game::effects::{GHOST_ABILITY, STEALTH_ABILITY};

/// The abilities of the effects an item carries.
fn effect_abilities(g: &Bench, item: u32) -> Vec<i32> {
    g.w.effects(item).unwrap().iter().map(|e| e.ability).collect()
}

/// An item and the slot it is put in, and whether a ghost gives it the ghost effect.
struct Ghost {
    case: &'static str,
    resref: &'static str,
    slot: i32,
    ghosted: bool,
}

const fn ghost(case: &'static str, resref: &'static str, slot: i32, ghosted: bool) -> Ghost {
    Ghost {
        case,
        resref,
        slot,
        ghosted,
    }
}

const GHOSTED: bool = true;
const NOT_GHOSTED: bool = false;

const GHOSTS: [Ghost; 2] = [
    ghost("a hand item", "sword", MAIN, GHOSTED),
    ghost("boots", "boots", BOOTS, NOT_GHOSTED),
];

/// When a ghost wears an item in a hand slot, the creature shall immediately give the item the ghost effect, and to an
/// item in another slot none. [`CCCreature::OnItemEquipped` 0x006C16E0 at 0x006C1855, 0x006C1889..0x006C1893;
/// `ApplyGhostVfxToItem`]
#[test]
fn a_ghosts_hand_item_gets_the_ghost_effect_and_other_gear_not() {
    for Ghost {
        case,
        resref,
        slot,
        ghosted,
    } in GHOSTS
    {
        let mut g = Bench::new();
        let c = g.stranger();
        crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap())
            .controller
            .ghost = 1;
        let item = g.loose(resref);
        assert!(g.equip_item(c, item, slot, -1), "{case}");
        assert_eq!(effect_abilities(&g, item).contains(&GHOST_ABILITY), ghosted, "{case}");
    }
}

/// Who wears the sword: the hero, a member of the party, or a creature outside it.
#[derive(Clone, Copy)]
enum Wearer {
    Hero,
    Stranger,
}

/// The wearer, and whether its stealth gives the sword the stealth effect.
struct Stealth {
    case: &'static str,
    wearer: Wearer,
    marked: bool,
}

const fn stealth(case: &'static str, wearer: Wearer, marked: bool) -> Stealth {
    Stealth { case, wearer, marked }
}

const STEALTH_ROWS: [Stealth; 2] = [
    stealth("a party member", Wearer::Hero, true),
    stealth("outside the party", Wearer::Stranger, false),
];

/// When a stealthed member of the party wears an item in a hand slot, the creature shall immediately give the item the
/// stealth effect, and a stealthed creature outside the party none. [`CCCreature::OnItemEquipped` 0x006C16E0 at
/// 0x006C1868..0x006C1881; `ApplyHandItemStealth`]
#[test]
fn a_stealthed_party_members_hand_item_gets_the_stealth_effect() {
    for Stealth { case, wearer, marked } in STEALTH_ROWS {
        let mut g = Bench::new();
        let c = match wearer {
            Wearer::Hero => g.w.hero(),
            Wearer::Stranger => g.stranger(),
        };
        crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap())
            .concealment
            .stealth_mode = 1;
        let sword = g.loose("sword");
        assert!(g.equip_item(c, sword, MAIN, -1), "{case}");
        assert_eq!(effect_abilities(&g, sword).contains(&STEALTH_ABILITY), marked, "{case}");
    }
}

/// When a ghost with a combat humanoid's model wears a hand item, the creature shall start the item's ghost effect once,
/// after the model's rebuild. [`CCCreature::OnItemEquipped` 0x006C16E0 at 0x006C1841, 0x006C1855..0x006C1893;
/// `BuildModel` 0x006BDC70 at 0x006BDD7E]
#[test]
fn a_hand_items_effect_is_added_after_the_models_rebuild_and_starts_once() {
    let mut g = Bench::new();
    // A combat humanoid whose model kind is not the row 0's.
    g.data.strings.insert(
        (crate::TABLE_APPEARANCE, "combatmodeltree".into(), OTHER_HUMANOID),
        "combat_humanoid.anb".into(),
    );
    let c = g.stranger();
    g.w.activity_mut(c).unwrap().active = true;
    g.w.model_state_mut(c).unwrap().appearance = OTHER_HUMANOID;
    let creature = g.w.get_mut(c).unwrap();
    crate::test_support::creature_data_mut(creature).controller.ghost = 1;
    let sword = g.loose("sword");
    assert!(g.equip_item(c, sword, MAIN, -1));
    let ghosts: Vec<i32> =
        g.w.effects(sword)
            .unwrap()
            .iter()
            .filter(|e| e.ability == GHOST_ABILITY)
            .map(|e| e.id)
            .collect();
    assert_eq!(ghosts.len(), 1);
    let started = g.w.visuals.shown();
    let started = started
        .iter()
        .filter(|(holder, id, _)| *holder == sword && *id == ghosts[0]);
    assert_eq!(started.count(), 1);
}

/// Whether the saved sword was in the active weapon set or a stowed one, and the ghost effects it has once put back.
struct Loaded {
    case: &'static str,
    set: i32,
    ghosts: usize,
}

const fn loaded(case: &'static str, set: i32, ghosts: usize) -> Loaded {
    Loaded { case, set, ghosts }
}

const LOADED: [Loaded; 2] = [loaded("the active set", 0, 1), loaded("a stowed set", 1, 0)];

/// When a saved sword is put back in a hand slot of a ghost's active weapon set, the creature shall immediately give it
/// the ghost effect; an item of a stowed set runs no on-equip. [`CCCreature::OnItemEquipped` 0x006C16E0 at
/// 0x006C1855..0x006C1893, 0x006C17CE; `Equipment` load 0x00797D10; `CCCreature::Load` 0x006BED8A, 0x006BEF69]
#[test]
fn a_loads_on_equip_gives_a_ghosts_hand_item_the_ghost_effect() {
    for Loaded { case, set, ghosts } in LOADED {
        let mut g = Bench::new();
        let c = g.stranger();
        crate::test_support::creature_data_mut(g.w.get_mut(c).unwrap())
            .controller
            .ghost = 1;
        let saved = SavedItem {
            resref: "sword".into(),
            stack: 1,
            ..Default::default()
        };
        let item = g
            .with(|f| {
                crate::game::items::saved::restore_item(&mut f.game, c, &saved, Holding::Slot { slot: MAIN, set })
            })
            .unwrap();
        let held = effect_abilities(&g, item)
            .iter()
            .filter(|a| **a == GHOST_ABILITY)
            .count();
        assert_eq!(held, ghosts, "{case}");
    }
}

/// When an item is put in a slot of the active set, the creature shall immediately write the item's base item in the
/// appearance slot the item's slot maps to. [`CCCreature::OnItemEquipped` 0x006C16E0 at 0x006C1801;
/// `CAppearance::SetSlotFromItem` 0x00748DA0]
#[test]
fn an_equip_writes_the_appearance_slot_from_the_item() {
    let mut g = Bench::new();
    let c = g.stranger();
    let sword = g.loose("sword");
    assert!(g.equip_item(c, sword, MAIN, -1));
    let base_item = g.data(sword).base_item;
    let looks = &crate::test_support::creature_data(g.w.get(c).unwrap()).slot_looks;
    assert_eq!(looks.get_slot_base_item(slot_of_inventory_slot(MAIN)), base_item as u16);
}
