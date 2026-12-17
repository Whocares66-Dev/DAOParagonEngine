//! An item's contracts as the scripts see them: its area (`CCItem::GetArea` 0x00753030); equipping and unequipping
//! (`CCCreature::Equip` 0x006BC7F0, `CCCreature::Unequip` 0x006B7690), the ammunition they make and destroy
//! (`MakeAmmunition` 0x006A0750, `DestroyMadeAmmo` 0x006A5CD0), the items a template makes
//! (`CCItem::CreateItemsFromTemplate` 0x007595A0), the training events they send (`TutorialControl::SendEvent`
//! 0x00693290), the quickbar's usable marks (`CCCreatureStats::UpdateQuickbarUsable` 0x0071D4A0) and the projectiles a
//! changed appearance lets go (`CCCreature::SetAppearance` 0x006C1400).

use crate::game::items::contract_tests::{Bench, POTION_ABILITY};
use crate::game::items::{ItemData, ItemTemplate};
use crate::gui::quickbar::QuickSlot;
use crate::gui::tutorials::user_set_paused;
use crate::math::Vec3;
use crate::scripting::commands::names::SET_QUICKSLOT_BAR;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// bitm_base's longsword row (the bench's [`Tables::new`](crate::game::items::contract_tests::Tables::new)).
const SWORD: i32 = 2;

/// An item held by `holder` (its location's owner), its own area left at `stale`.
fn held_item(w: &mut World, holder: u32, stale: u32) -> u32 {
    let item = w.add(ObjectType::Item, "i", "i", stale, Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: 1,
        stack: 1,
        ..Default::default()
    });
    data.owner = holder;
    w.insert_part(item, data);
    item
}

/// GetArea (223, `ScriptCommand::GetAreaOrAttackTarget` 0x00655000) reads the object's own area dword (`MOV ESI,
/// [EAX+0x254]`, 0x00655048) and makes no call to the holder: a held item answers the area it holds, whatever its
/// holder's, and an item with no holder or one in the party's pool answers its own too.
#[test]
fn get_area_0x00655000_reads_a_held_items_own_area() {
    let (mut w, area) = world();
    let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let holder = creature(&mut w, area, 0, Vec3::ZERO);
    let item = held_item(&mut w, holder, area);
    w.put_in_area(holder, other);
    assert_eq!(call(&mut w, holder, 223, &[O(item)]), [O(area)]);
    let party = w.party();
    let pooled = held_item(&mut w, party, area);
    assert_eq!(call(&mut w, holder, 223, &[O(pooled)]), [O(area)]);
    let loose = held_item(&mut w, OBJECT_INVALID, area);
    assert_eq!(call(&mut w, holder, 223, &[O(loose)]), [O(area)]);
    assert_eq!(
        call(&mut w, holder, 223, &[O(area)]),
        [O(OBJECT_INVALID)],
        "an area is no object"
    );
}

/// `UserTogglePauseMessage` (0x006403C0) in a paused training mode whose step waits for 1069: the toggle asks for
/// the unpause (0x006403D6 SETZ) with byPlayer 1 (0x006403C7), so SetPaused sends the step its event (0x005D67CF),
/// which genev_tutorial hears before the call returns, and the game goes on.
#[test]
fn user_toggle_pause_0x006403c0_sends_the_waiting_step_its_unpause_event() {
    let mut r = Bench::new();
    r.training(crate::world::TRAINING_UNPAUSE, 0);
    r.w.set_paused(true, false);
    let pause = !r.w.paused();
    assert!(r.with(|f| user_set_paused(&mut f.game, pause)));
    assert!(!r.w.paused());
    assert_eq!(r.tutorial_int("kind"), Some(crate::world::TRAINING_UNPAUSE));
}

/// `TutorialControl::SendEvent` (0x00693290), from the player's unpause (`SetPaused` 0x005D67CF): past its gates it
/// asks for the controlled creature and, there being one (0x006932F8), runs genev_tutorial on it at once, before
/// the call returns: the script's event targets the creature (DeliverEventScript gives an untargeted event its
/// object) and has no creator (`CScriptEvent::CScriptEvent` 0x0069BAC0), its int 0 the training mode. Nothing is
/// left queued. With no controlled creature nothing is sent, and the unpause still goes on (0x005D67CF goes on to
/// the unpause whatever SendEvent did). The gates: the player's unpause passes no event (0x006932BE); no training
/// mode (0x006932D3) or another awaited type (0x006932E3) sends nothing.
#[test]
fn send_event_0x00693290_runs_genev_tutorial_on_the_controlled_creature_at_once() {
    let mut r = Bench::new();
    let hero = r.training(1069, 0);
    r.w.set_paused(true, false);
    let queued = r.w.queue_len();
    assert!(r.with(|f| user_set_paused(&mut f.game, false)));
    assert!(!r.w.paused());
    assert_eq!(r.tutorial_int("kind"), Some(1069));
    assert_eq!(r.tutorial_int("int0"), Some(2), "the mode is the event's int 0");
    assert_eq!(r.tutorial_object("target"), Some(hero));
    assert_eq!(r.tutorial_object("creator"), Some(OBJECT_INVALID));
    assert_eq!(r.w.queue_len(), queued, "delivered inside the call, not queued");

    let mut r = Bench::new();
    r.training(1069, 0);
    r.w.party_state_mut().selection.put(&[]);
    r.w.set_paused(true, false);
    assert!(r.with(|f| user_set_paused(&mut f.game, false)));
    assert_eq!(
        r.tutorial_int("kind"),
        None,
        "no controlled creature: nothing sent (0x006932F8)"
    );

    // No training mode: the unpause is not the training's, and nothing is sent.
    let mut r = Bench::new();
    r.training(1069, 0);
    r.w.interface_mut().training_mode = 0;
    r.w.set_paused(true, false);
    assert!(r.with(|f| user_set_paused(&mut f.game, false)));
    assert_eq!(r.tutorial_int("kind"), None);
    // A step awaiting another type hears nothing of an equip.
    let mut r = Bench::new();
    let hero = r.training(1070, 0);
    let sword = r.item_of(SWORD);
    assert!(r.equip_item(hero, sword, 0, -1));
    assert_eq!(r.tutorial_int("kind"), None);
}

/// `CCCreatureStats::UpdateQuickbarUsable` (0x0071D4A0) is a round-robin: each call asks `CanUseAbility` of the one
/// slot at the cursor and moves the cursor on (0x0071D53E), and only the call that ends the cycle publishes the
/// reasons to the ability instances (`PublishQuickslotReasons` 0x0071D2B0, `SetInstanceError` 0x0062AFD0). So an
/// item slot whose item is gone shows its reason only once every slot of the bar has been asked. A creature neither
/// controlled (0x0071D4F3) nor selected (0x0071D4F7: none selected; 0x0071D50F: another) is not refreshed, the
/// selected one is; a creature with no bars (0x0071D4B4) is left alone.
#[test]
fn update_quickbar_usable_0x0071d4a0_publishes_once_a_cycle() {
    let mut r = Bench::new();
    let hero = r.w.hero();
    crate::game::party::selection::set_selection(&mut r.w, hero, false);
    let mut bar = crate::gui::quickbar::Quickbar::default();
    for n in 0..3 {
        let mut slot = QuickSlot::ability(POTION_ABILITY);
        slot.tag = format!("potion{n}");
        slot.template = format!("potion{n}_resref");
        bar.slots.insert((0, n), slot);
    }
    r.w.interface_mut().quickbars.insert(hero, bar);
    // The bar is rebuilt each frame by the creature's update (`RefreshIsInParty` 0x006BD4D0): its item instances
    // exist.
    r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(&mut f.game, hero));
    let errors = |w: &World| -> Vec<i32> {
        let bar = &w.interface().quickbars[&hero];
        (0..3)
            .map(|n| bar.error(POTION_ABILITY, &format!("potion{n}")))
            .collect()
    };
    for _ in 0..2 {
        r.with(|f| crate::gui::quickbar::update_quickbar_usable(&mut f.game, hero));
        assert_eq!(errors(&r.w), [-1, -1, -1], "nothing shown before the cycle ends");
    }
    r.with(|f| crate::gui::quickbar::update_quickbar_usable(&mut f.game, hero));
    assert_eq!(errors(&r.w), [crate::game::abilities::gate::REASON_NO_ITEM; 3]);

    // Another creature's bar, neither controlled nor selected, is left as it is.
    let other = creature(&mut r.w, r.area, 0, Vec3::ZERO);
    let mut bar = crate::gui::quickbar::Quickbar::default();
    bar.slots.insert((0, 0), QuickSlot::ability(POTION_ABILITY));
    r.w.interface_mut().quickbars.insert(other, bar);
    r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(&mut f.game, other));
    r.with(|f| crate::gui::quickbar::update_quickbar_usable(&mut f.game, other));
    assert_eq!(r.w.interface().quickbars[&other].error(POTION_ABILITY, ""), -1);
    r.w.interface_mut().selected_char = Some(hero);
    r.with(|f| crate::gui::quickbar::update_quickbar_usable(&mut f.game, other));
    assert_eq!(
        r.w.interface().quickbars[&other].error(POTION_ABILITY, ""),
        -1,
        "another is selected"
    );
    // Selected, its one-slot bar is a cycle of one.
    r.w.interface_mut().selected_char = Some(other);
    r.with(|f| crate::gui::quickbar::update_quickbar_usable(&mut f.game, other));
    assert_eq!(
        r.w.interface().quickbars[&other].error(POTION_ABILITY, ""),
        crate::game::abilities::gate::REASON_NO_ITEM
    );
    // No bars: nothing to refresh, nothing made.
    let bare = creature(&mut r.w, r.area, 0, Vec3::ZERO);
    r.w.interface_mut().selected_char = Some(bare);
    r.with(|f| crate::gui::quickbar::update_quickbar_usable(&mut f.game, bare));
    assert!(!r.w.interface().quickbars.contains_key(&bare));
}

/// `AbilityChains::RebuildMovieQuickSlots` (0x0062E680) makes the instance of an item slot's ability only while the
/// party data is dirty (0x0062E688, cleared at 0x0062E7B0) and only for a slot whose resref (+0x20) is not empty
/// (`CResRef::IsNotEmpty` 0x0062E750, the test before `CreateAbilityInstance` 0x0062E763).
/// `PublishQuickslotReasons` (0x0071D2B0) reaches an instance through `SetInstanceError` (0x0062AFD0), which sets
/// nothing where `FindInstance` finds none: so a slot of an item with no template shows no reason, and a slot given
/// its template after the rebuild has none until `SetQuickslotBar` (0x00719B07) or `SetQuickslot` (0x0071F47C)
/// marks the bar dirty again.
#[test]
fn rebuild_movie_quick_slots_0x0062e680_makes_an_item_instance_only_for_a_slot_with_a_resref_while_dirty() {
    let mut r = Bench::new();
    let hero = r.w.hero();
    crate::game::party::selection::set_selection(&mut r.w, hero, false);
    let mut bar = crate::gui::quickbar::Quickbar::default();
    for n in 0..2 {
        let mut slot = QuickSlot::ability(POTION_ABILITY);
        slot.tag = format!("potion{n}");
        bar.slots.insert((0, n), slot);
    }
    bar.slots.get_mut(&(0, 1)).unwrap().template = "potion1_resref".into();
    r.w.interface_mut().quickbars.insert(hero, bar);
    let cycle = |r: &mut Bench| {
        r.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(&mut f.game, hero));
        for _ in 0..2 {
            r.with(|f| crate::gui::quickbar::update_quickbar_usable(&mut f.game, hero));
        }
        let bar = &r.w.interface().quickbars[&hero];
        [
            bar.error(POTION_ABILITY, "potion0"),
            bar.error(POTION_ABILITY, "potion1"),
        ]
    };
    assert_eq!(
        cycle(&mut r),
        [-1, crate::game::abilities::gate::REASON_NO_ITEM],
        "only the slot with a resref has an instance to show its reason"
    );
    // The first slot is given its resref, but the bar is not dirty: nothing is rebuilt.
    r.w.interface_mut()
        .quickbars
        .get_mut(&hero)
        .unwrap()
        .slots
        .get_mut(&(0, 0))
        .unwrap()
        .template = "potion0_resref".into();
    assert_eq!(cycle(&mut r)[0], -1, "a clean bar is not rebuilt");
    // SetQuickslotBar (328) marks it dirty, and the rebuild makes the instance.
    r.call(hero, SET_QUICKSLOT_BAR, &[O(hero), I(1)]);
    r.call(hero, SET_QUICKSLOT_BAR, &[O(hero), I(0)]);
    assert_eq!(cycle(&mut r)[0], crate::game::abilities::gate::REASON_NO_ITEM);
}

/// `CAppearance::SlotOfInventorySlot` (0x007480D0), `Items::MaskToSlot` (0x00A66490), `SetSlotFromItem`
/// (0x00748DA0) and `ClearInventorySlot` (0x007489C0): the appearance slot an item's looks go in, and what equip
/// and unequip write there (the heraldry list a save keeps, GFF4 0x3FC6).
#[test]
fn slot_of_inventory_slot_and_mask_to_slot_pick_the_appearance_slot_that_equip_and_unequip_write() {
    /// Fixture: a chest item's base item and variation.
    const BASE_ITEM: u16 = 123;
    /// Fixture: a chest item's variation.
    const VARIATION: u8 = 4;
    /// Fixture: the chest's inventory slot.
    const CHEST: i32 = 4;
    /// Fixture: a heraldry byte.
    const HERALDRY: u8 = 9;
    /// Fixture: a material.
    const MATERIAL: i32 = 33;
    // An inventory slot with no appearance slot writes nothing.
    /// Fixture: an inventory slot with no appearance slot.
    const NO_APPEARANCE_SLOT: i32 = 3;

    use crate::animation::character::{
        NO_BASE_ITEM, NO_SLOT, NO_VARIATION, SlotLooks, mask_to_slot, slot_of_inventory_slot,
    };
    assert_eq!(
        [0, 1, 2, 3, 4, 5, 6, 7, 8].map(slot_of_inventory_slot),
        [3, 4, 4, NO_SLOT, 0, 5, 2, 1, 6]
    );
    // The lowest set bit of the mask, none past bit 19 or for an empty mask.
    assert_eq!(
        [0b1010, 0, 1 << 19, 1 << 20].map(mask_to_slot),
        [1, NO_SLOT, 19, NO_SLOT]
    );
    let mut looks = SlotLooks::default();
    looks.set_slot_from_item(CHEST, BASE_ITEM, VARIATION, HERALDRY, MATERIAL);
    assert_eq!((looks.heraldry[0], looks.material[0]), (Some(HERALDRY), MATERIAL));
    // The base item and variation are kept too (0x00748DA0: SetSlotBaseItem, SetSlotVariation), read by 0x00747CF0,
    // 0x00747D30.
    assert_eq!(
        (looks.get_slot_base_item(0), looks.get_slot_variation(0)),
        (BASE_ITEM, VARIATION)
    );
    looks.set_slot_from_item(NO_APPEARANCE_SLOT, BASE_ITEM, VARIATION, HERALDRY, MATERIAL);
    assert_eq!(looks.heraldry.iter().flatten().count(), 1);
    looks.clear_inventory_slot(CHEST);
    assert_eq!((looks.heraldry[0], looks.material[0]), (Some(0xFF), -1));
    assert_eq!(
        (looks.get_slot_base_item(0), looks.get_slot_variation(0)),
        (NO_BASE_ITEM, NO_VARIATION)
    );
    // A slot nothing has written holds the constructor's -1 and a slot of 7 or more answers 0xFF (0x00747DC5).
    let fresh = SlotLooks::default();
    assert_eq!(fresh.get_slot_material_type(3), -1);
    assert_eq!(fresh.get_slot_material_type(7), 0xFF);
    assert_eq!(fresh.get_slot_material_type(NO_SLOT), 0xFF);
    // A slot of 7 or more is not kept (0x00747D90, 0x00747DD0).
    looks.set_slot_heraldry(7, 1);
    looks.set_slot_material_type(NO_SLOT, 1);
    assert_eq!(looks.heraldry.iter().flatten().count(), 1);
}
