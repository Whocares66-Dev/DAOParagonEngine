use super::super::{EQUIP_EVENT_FLAG, EVENT_EQUIP, EVENT_UNEQUIP, SLOT_MAIN, SLOT_OFFHAND, WEAPON_SLOTS, active_set};
use super::ammunition::is_made;
use super::slot_item;
use crate::animation::character::{MODEL_KIND_S, get_model_kind};
use crate::animation::trees;
use crate::game::Game;
use crate::game::abilities::passives;
use crate::game::combat::attack::deathblow_start::combat_humanoid_look;
use crate::game::combat::{is_creature, melee_ring, modal};
use crate::game::effects::{self, hand_items, suspend};
use crate::game::items::loot;
use crate::scripting::delivery;
use crate::world::World;
use crate::world::creature::{drawn_weapons, set_sound_set};
use crate::world::game::Data;

/// `CCCreature::SetAppearance` (0x006C1400) as its script and creation callers reach it: unforced, with no copy kept
/// (its second argument 0, 0x006C15E3) and its third 0 (0x006C1484), so the creature's appearance is set and its model
/// built again. `changed` is the function's compare (0x006C1458 to 0x006C147F): the appearance given has another row
/// (+0x58) or gender (+0x50) than the creature's own (+0x7B0), which the caller has worked out as it wrote the new one.
/// - The creature is filed under LOD class 1 (+0x240 at 0x006C1551), changed or not.
/// - A changed appearance has the stats' modal check as for a shapechange (`CheckModalAbilities(0, 0, 1)` 0x0071DEE0 at
///   0x006C1591, the force byte clear), the projectiles stuck in it removed (0x00679A00 at 0x006C15AA) and its visual
///   effects stopped (slot 0x8C at 0x006C15B9, `CCCreature::RemoveVisualEffects` 0x006A9460: `StopAllEffectVisuals`
///   0x007A0750 for its holder), which the rebuild's apply of its effects starts again ([`build_model`]).
/// - Then `BuildModel` (0x006BDC70 at 0x006C16B8) with the change.
///
/// Left, the host's: the scene control (`SetSceneControlled(1)` 0x00698E50 at 0x006C149C, which
/// [`crate::world::objects::scene::scene_controlled_list`] derives for every creature), the first model level of a
/// model that has none yet (0x006C14AB to 0x006C154A, the band pass's), the model's load callback (0x006C1565), the
/// selection ring put back to row 0 (`SetSelectionVfx(0, 0)` 0x006A5F90 in 0x006A9460, render/vfx/rings.rs), the held
/// items' models reloaded (0x006A0710) and the weapon trees of a creature that is no combat humanoid
/// (`AddWeaponAnimationTrees(2)` 0x006B8E70 at 0x006C15DE, in [`crate::animation::trees::built_trees`]). Not reached:
/// the creature that may not build its model (+0x7B4) or has no animation base (0x006C1452), which the script world
/// does not hold; the forced call and the kept copy (their callers, `ForScript_LoadItemsFromTemplate` 0x006C1E30,
/// `ForScript_PreloadCharGen` 0x007C0480 and the binds of a cut and a dialogue, are not this path). A third argument
/// set (`SetItemHeraldry` 0x0065D7D0, PUSH 0x1 at 0x0065D87E, and the equip handlers `OnItemEquipped` 0x006C16E0 and
/// `OnItemUnequipped` 0x006C19F0 for the weapon slots 0, 1 and 2) goes straight to `BuildModel` (JZ at 0x006C1492 to
/// 0x006C1693) and is [`build_model`] alone where they call it; the equip handlers' other slots pass 0 with the
/// creature's own appearance and call this, unchanged.
pub(crate) fn set_appearance(game: &mut Game<'_>, creature: u32, changed: bool) {
    if !is_creature(game.world, creature) {
        return;
    }
    if let Some(m) = game.world.model_state_mut(creature) {
        m.lod_class = crate::rendering::model_lod_level::LOD_CLASS_LEFT; // 0x006C1551
    }
    if changed {
        modal::check_modal_abilities(game, creature, false, 0, true); // CALL 0x0071DEE0 at 0x006C1591
        super::remove_projectiles_stuck_in(game.world, creature); // CALL 0x00679A00 at 0x006C15AA
        effects::stop_all_effect_visuals(game.world, creature); // slot 0x8C at 0x006C15B9
    }
    build_model(game, creature, changed); // CALL 0x006BDC70 at 0x006C16B8
}

/// What `CCCreature::BuildModel` (0x006BDC70) does for effects, reached from `CCCreature::SetAppearance` (0x006C1400,
/// CALL at 0x006C16B8): for an appearance whose model kind is not [`MODEL_KIND_S`] (`CAppearance::GetModelKind(0)`
/// 0x007490D0, 0x006BDD55) and that is a combat humanoid (`CAppearance::IsCombatHumanoid` 0x0069F030, 0x006BDD61), both
/// read of the appearance being built, which its callers have already given the creature, `ReapplyGoreThreshold` (CALL
/// at 0x006BDD7E, 0x006B19B0: the hand items' effects removed and applied again, `reapply_hand_item_effects`), and,
/// only where its third argument is set (`changed`, tested at 0x006BE004), the creature's and its items' effects
/// applied again in any mode but loading (`build_model_effects`, CALLs at 0x006BE0AF and 0x006BE0F0). `SetAppearance`
/// gives that argument 1 for a forced call or an appearance whose row (+0x58) or byte +0x50 (the gender) is not the
/// creature's own (0x006C147F), 0 otherwise. `OnItemEquipped` and `OnItemUnequipped` pass the creature's own appearance
/// object (`*(this + 0x7B0)`, 0x006C16E0, 0x006C19F0) and force 0, so for them it is 0 and the creature's effects are
/// not applied again by the rebuild (an item outside the hand slots has its own at 0x006C1864), as for a script's
/// heraldry, race or material type (0x0065D7D0, 0x0065A600, 0x00756540); a script's change of the appearance type or of
/// the gender (0x00674C80, 0x0065A470) passes a new appearance, 1 where its row or gender differs. Left: the rebuild's
/// conditions that depend on the model the host holds (`SetAppearance` answers at once where the creature may not build
/// its model, +0x7B4, or has no animation base). `BuildModel`'s head (0x006BDCD0 to 0x006BDD2B, the model's place and
/// facing put into the animation base) and the trees' load (the test at 0x006BDDEB) are the host's.
///
/// The changed branch (0x006BE004) goes in the exe's order: the sound set
/// ([`crate::world::creature::set_sound_set::rebuild_sound_set`], 0x006BE00E to 0x006BE08F, the copy's row against the
/// row it was made with, the creature's original appearance), the effects (0x006BE094 to 0x006BE0F9), the melee rings
/// made again, empty, from the new appearance's rows (`CreateMeleeRings` 0x006AC2A0 at 0x006BE1E6), and for a humanoid
/// (`ForScript_IsHumanoid` 0x006A25A0 at 0x006BE1ED, over the appearance just copied in) `RefreshWeaponStyleTrees`
/// (0x006B8D40 at 0x006BE1F8: the weapon set record and style chosen again,
/// [`recompute_weapon_style`](crate::game::items::equipment::recompute_weapon_style), which tests the humanoid itself).
/// The trees that follow it (`AddWeaponAnimationTrees(0)`, `UpdateWeaponTrees(0, 0)`) and the body overlay's ask are in
/// the set the host builds ([`crate::animation::trees::built_trees`]). An unchanged rebuild (an equip's, a heraldry's,
/// a material's, a race's) jumps past all of it (the JZ at 0x006BE008): the sound set and the style stay what they
/// were.
pub(crate) fn build_model(game: &mut Game<'_>, creature: u32, changed: bool) {
    let data = game.tables;
    let humanoid = is_creature(game.world, creature)
        && game.world.model_state(creature).is_some_and(|m| {
            get_model_kind(data, m.appearance) != MODEL_KIND_S && combat_humanoid_look(data, m.appearance)
        });
    if humanoid {
        hand_items::reapply_hand_item_effects(game, creature);
    }
    let Some(original) = game
        .world
        .creature(creature)
        .filter(|_| changed)
        .zip(game.world.model_state(creature))
        .map(|(c, m)| c.original_appearance.unwrap_or(m.appearance))
    else {
        return;
    };
    set_sound_set::rebuild_sound_set(game.world, game.tables, creature, original); // 0x006BE00E to 0x006BE08F
    hand_items::build_model_effects(game, creature);
    game.world.rebuild_physics_at_position(game.tables, creature); // `RebuildPhysicsAtPosition` 0x006B7530
    melee_ring::create_melee_rings(game.world, game.tables, creature); // CALL 0x006AC2A0 at 0x006BE1E6
    super::recompute_weapon_style(game.world, game.tables, creature); // CALL 0x006B8D40 at 0x006BE1F8
}

/// EQUIP or UNEQUIP, delivered at once to the creature (`CCCreature::OnItemEquipped` 0x006C16E0, `OnItemUnequipped`
/// 0x006C19F0): object 0 the item, int 0 the slot, and for EQUIP alone int 1 bit 7 of the global inventory flags.
/// First, as the creature's item-equipped and -unequipped handlers do, its weapon condition and the passives on it
/// (properties.rs).
///
/// For UNEQUIP this is `OnItemUnequipped` from 0x006C1A62 on, in the exe's order: the item's own effects stopped
/// (0x006C1A6B); then, unless the creature is a corpse with loot to take (`HasLootableBodyBag` 0x006AB100, 0x006C1A6F),
/// the appearance's slot cleared (0x006C1A84), the weapon style and its trees (0x006C1A8B, 0x006C1A95), the model's
/// rebuild (`SetAppearance`, 0x006C1ABF) and the wielded weapons (0x006C1AC7); the passives for the weapon condition
/// (0x006C1AD5); then the event where the creature has type 12 enabled (0x006C1ADE) and the item is not made ammunition
/// (+0x5D0, 0x006C1AF2), with the slot its only int (0x006C1B59). What comes before, the wearer cleared (0x006C1A28:
/// the item is out of its slot, [`wearer`](crate::game::items::item_props::wearer)) and the effects and stats off, is
/// the removal's ([`remove_stats`](super::remove_stats)). Left as for EQUIP: the attribute's slot +0x24 (0x006C1A37),
/// `SetAppearance`'s weapon-slot byte (0x006C1A9A to 0x006C1AB9), the party's byte +0x4AA for the hero (0x006C1BD2)
/// and the event's allocation (0x006C1B01).
///
/// For EQUIP this is `OnItemEquipped` from 0x006C17F2 on, in the exe's order: the appearance's slot (0x006C1801), the
/// weapon style and its trees (0x006C1808, 0x006C1812), the model's rebuild (`SetAppearance`, 0x006C1841), the wielded
/// weapons (0x006C1850), the item's effects replayed or, in a weapon slot, its stealth and ghost treatments
/// (0x006C1855), the passives for the weapon condition (0x006C18A8), then the event where the creature has type 11
/// enabled (`IsEventEnabled`, 0x006C18B1: the delivery's gate) and the item is not made ammunition (+0x5D0,
/// 0x006C18C5). What comes before, the two-hander's unequips and the stats, is the move's
/// ([`equip_move`](super::loadout::equip_move)); a load's on-equip has no stats to add.
///
/// Left, having nothing to do here: the equipment attribute's slot +0x24 (0x006C17C5) is `Stub::ReturnZero` 0x004137B0
/// for a creature; `SetAppearance`'s weapon-slot byte (0x006C1837) only picks the model's scene control, LOD and load
/// steps, the host's; the party's byte +0x4AA set for the hero (0x006C19C3) is read by the inventory screen's close
/// alone (0x00731691, 0x00731A55) to draw and save the hero's portrait again, the host's interface; `ItemMove`'s
/// destructor (0x006C1757, 0x006C17A1) and the event's allocation (0x006C18E0) are memory.
pub(crate) fn equip_event(game: &mut Game<'_>, kind: i32, creature: u32, item: u32, slot: i32) {
    // The weapon style is worked out again (`0x006B8D40`) by both handlers (`0x006C1808`, `0x006C1A8B`), but the
    // on-unequip of a corpse being looted skips it (`0x006C1A6F`). The appearance's part (`0x007489C0`, the slot by
    // `CAppearance::SlotOfInventorySlot` `0x007480D0`) and `CCCreature::SetAppearance`, the model rebuild's other way
    // to the style, sit in the same skipped block of `0x006C19F0`, so nothing recomputes it there. The appearance's
    // slot is written from the item on an equip (`SetSlotFromItem` 0x00748DA0, at 0x006C1801) and cleared on an unequip
    // (`ClearInventorySlot` 0x007489C0), the latter in the same skipped block as the rebuild.
    let (base_item, variation, heraldry, material) = game.world.item(item).map_or((0, 0, 0, 0), |i| {
        (i.base_item as u16, i.variation as u8, i.heraldry as u8, i.material)
    });
    if kind == EVENT_UNEQUIP {
        // The item's holder slot 0x18, `SEffectsHolder::RemoveAllEffects` 0x007A1710 (`CALL EDX` at 0x006C1A6B, after
        // the item's stats come off): its effects' remove handlers run and they stay on its record, the visuals
        // stopped, for the next equip's apply to make again (`suspend::apply_all_effects`).
        suspend::remove_all_effects_keep(game, item); // CALL EDX at 0x006C1A6B
    }
    let keep_style = kind == EVENT_UNEQUIP && keeps_style_on_unequip(game.world, game.tables, creature);
    if kind == EVENT_EQUIP {
        if let Some(o) = game.world.creature_mut(creature) {
            o.slot_looks
                .set_slot_from_item(slot, base_item, variation, heraldry, material);
        }
    } else if !keep_style && let Some(o) = game.world.creature_mut(creature) {
        o.slot_looks.clear_inventory_slot(slot);
    }
    if !keep_style {
        let stored = weapon_record(game.world, creature);
        super::recompute_weapon_style(game.world, game.tables, creature);
        apply_equip_trees(game.world, game.tables, kind, creature, item, stored);
        // `SetAppearance` with the creature's own appearance (unchanged), its third argument 1 for the weapon slots 0,
        // 1 and 2 (0x006C1817 to 0x006C1829, 0x006C1A9A to 0x006C1AAC), which goes straight to `BuildModel`
        // (0x006C1693), and 0 for every other slot, which takes the whole of it.
        if WEAPON_SLOTS.contains(&slot) {
            build_model(game, creature, false); // CALL 0x006BDC70 at 0x006C16B8
        } else {
            set_appearance(game, creature, false); // CALL 0x006C1400 at 0x006C1841, 0x006C1ABF
        }
        // `RefreshWieldedWeapons` (0x006A6640) follows the style in both handlers (0x006C1850, 0x006C1AC7), under the
        // same gate.
        if is_creature(game.world, creature)
            && let Some(c) = game.world.creature_mut(creature)
        {
            drawn_weapons::refresh_wielded_weapons(c, slot);
        }
        crate::animation::body_trees::drain_tree_orders(game.world, game.tables, creature);
    }
    if kind == EVENT_EQUIP {
        // After the model's rebuild and the wielded weapons (0x006C1855, the weapon byte made at 0x006C1817 to
        // 0x006C1829): outside the weapons' slots (main hand, off hand, ranged) the item's effect record is replayed
        // (holder slot 0x14 with 0, `SEffectsHolder::ApplyAllEffects` 0x007A17D0, CALL EDX at 0x006C1864); in them the
        // item gets the stealth and ghost treatments of a hand item (0x006C1881, 0x006C1893). Neither is inside the
        // +0xC58 test that keeps a loading creature's item stats off, so a load's on-equip does both.
        if WEAPON_SLOTS.contains(&slot) {
            hand_items::hand_item_equipped(game, creature, item);
        } else {
            suspend::apply_all_effects(game, item, crate::game::effects::life::Notify::Quiet); // CALL EDX at 0x006C1864
        }
    }
    passives::reapply_passives_for_weapons(game, creature); // CALL 0x006C18A8
    // The event is gated on the item's +0x5D0 (DAOLib dev/ITEMS.md, "EVENT_TYPE_EQUIP"): made ammunition raises none.
    if is_made(game.world, item) {
        return;
    }
    // EQUIP's int 1 is bit 7 of the global inventory flags (0x006C194B); UNEQUIP carries the slot alone.
    let e = if kind == EVENT_EQUIP {
        let screen_equip = game.world.inventory_flags().0 & EQUIP_EVENT_FLAG != 0;
        crate::scripting::event_types::equip::on_item_equipped(creature, item, slot, screen_equip)
    } else {
        crate::scripting::event_types::unequip::on_item_unequipped(creature, item, slot)
    };
    if let Err(error) = delivery::run_on_object(game, creature, e) {
        game.note(format!("event {kind} of {creature}: {error}"));
    }
}

/// The weapon set record the creature's combat data holds (`CCCombatData` +0x1C).
fn weapon_record(world: &World, creature: u32) -> crate::game::combat::combat_data::WeaponSet {
    world.creature(creature).map_or_default(|o| o.combat.weapon_set())
}

/// The animation trees an item's equip or unequip asks of its wearer's animation set, as the handlers make the calls
/// (`OnItemEquipped` 0x006C16E0 at 0x006C1808 and 0x006C1812, `OnItemUnequipped` 0x006C19F0 at 0x006C1A8B and
/// 0x006C1A95): `RefreshWeaponStyleTrees` (0x006B8D40; `stored` is the record held before it) then
/// `ApplyWieldModelTrees` (0x006B78D0) with kind 0 at an equip and 2 at an unequip. They queue as `ApplyAnimationTree`
/// orders for the host that has the figure (the host of a creature drawn later builds its set from the equipment,
/// `built_trees`); the body overlay's ask for an item with EquippableSlots bit 0x10 is left for it too.
fn apply_equip_trees(
    world: &mut World,
    tables: &dyn Data,
    kind: i32,
    creature: u32,
    item: u32,
    stored: crate::game::combat::combat_data::WeaponSet,
) {
    use crate::animation::trees::{APPLY, REMOVE, WieldModel, apply_wield_model_trees};
    use crate::world::properties::TreeOrder;
    let data = tables;
    let Some(base) = world.item(item).map(|i| i.base_item) else {
        return;
    };
    let Some(m) = is_creature(world, creature)
        .then(|| world.model_state(creature))
        .flatten()
    else {
        return;
    };
    let humanoid = combat_humanoid_look(data, m.appearance);
    let chosen = weapon_record(world, creature);
    let applied = apply_wield_model_trees(humanoid, &WieldModel::of(data, base));
    let tree_kind = if kind == EVENT_EQUIP { APPLY } else { REMOVE };
    let style_orders = trees::refresh_weapon_style_trees(humanoid, stored, chosen);
    if let Some(o) = world.creature_mut(creature) {
        o.wield_overlay_ask |= applied.ask_body_overlay;
    } else {
        return;
    }
    for (kind, name) in style_orders {
        crate::animation::body_trees::apply_tree_order(
            world,
            data,
            creature,
            TreeOrder::Apply {
                kind,
                name: name.to_owned(),
            },
        );
    }
    for name in applied.trees {
        crate::animation::body_trees::apply_tree_order(
            world,
            data,
            creature,
            TreeOrder::Apply { kind: tree_kind, name },
        );
    }
}

/// A creature's weapon style (`GetWeaponStyle`, `0x006A3C30`: its combat data's `+0x5C`),
/// read in the exe by lib-agent-2 (2026-10-18, lib-agent-2-wstyle.md): chosen only for a
/// creature whose apr_base `CombatModelTree` contains "combat_humanoid" (the gate `0x006A25A0`
/// to `0x0069F030`), else 0; then the chooser `0x007C3500` from the main hand, then the off hand
/// (bitm_base `Type`; the chooser has no `WeaponWield` column), the record's id mapped by `0x007C3600`:
/// - main empty, or its Type not 2 (a bow, a staff, ...): the default record, 0;
/// - main Type 2 with EquippableSlots 1 (two-handed): TW, 3, the off hand not looked at;
/// - main Type 2 one-handed: off empty OW, 1; off a shield (3) WS, 1; off Type 2 DW, 2; any
///   other off hand the default, 0.
///
/// This reads the stored field (`0x006A3C30`: `creature+0xC60`, `+0x5C`); [`recompute_weapon_style`]
/// writes it at the exe's three call points. A corpse's unequip does not recompute it when the creature is dead
/// and has a body bag (`+0x790`) with loot (`0x006A90D0`) or a non-empty inventory (`+0x678`) (`0x006AB100`,
/// `0x006C1A6F`).
pub(crate) fn weapon_style(world: &World, creature: u32) -> i32 {
    world.creature(creature).map_or(0, |o| o.combat.weapon_style().number())
}

/// `0x006B8D40`: the weapon style chosen again and stored (`0x007C3600`) when it differs. Its callers are three (DAOLib
/// dev/ITEMS.md, "When it is recomputed"): `0x006BE1F8` (the animation player's setup, `0x006BDC70`, for a changed
/// appearance only: [`build_model`]), the on-equip (`0x006C1808`) and the on-unequip (`0x006C1A8B`, not for a corpse
/// being looted). A creature whose appearance fails the gate keeps what it had. There is no other writer and no
/// per-frame recompute.
pub(crate) fn recompute_weapon_style(world: &mut World, tables: &dyn Data, creature: u32) {
    let Some(appearance) = is_creature(world, creature)
        .then(|| world.model_state(creature))
        .flatten()
        .map(|m| m.appearance)
    else {
        return;
    };
    // The hands' items as the exe reads them for a choice by weapon (the active set's main and off hand, `0x007F4EA0`,
    // set -1, the active one: the lookup `0x00797C00` replaces a set not below the count by the active).
    let set = active_set(world, creature);
    let base = |slot| slot_item(world, creature, slot, set).map(|(_, i)| i.base_item);
    // `ChooseWeaponSetRecord` (0x007C3500): the record's id, and the style `SetWeaponSetRecord` (0x007C3600) makes of
    // it.
    let Some(record) =
        crate::game::combat::combat_data::WeaponSet::of_hands(tables, appearance, base(SLOT_MAIN), base(SLOT_OFFHAND))
    else {
        return;
    };
    if let Some(o) = world.creature_mut(creature) {
        o.combat.set_weapon_set(record);
    }
}

/// The changed appearance's projectiles (`CCCreature::SetAppearance` 0x006C1400, when the row or the gender differs or
/// the call forces it, 0x006C1575): after the stats' modal check, every projectile stuck in the creature is removed
/// (`CProjectileManager::RemoveProjectilesStuckInTarget` 0x00679A00 at 0x006C15AA), so a shapechanged creature's arrows
/// vanish at once. The host removes them ([`StuckRemoval`](crate::game::combat::projectile_manager::StuckRemoval) told;
/// a creature told twice has nothing stuck in it the second time).
pub(crate) fn remove_projectiles_stuck_in(world: &mut World, creature: u32) {
    world.tell(crate::game::combat::projectile_manager::StuckRemoval { target: creature });
}

/// The creatures whose stuck projectiles were told to go, kept, not taken, in order.
#[cfg(test)]
pub(crate) fn stuck_removals_told(world: &World) -> Vec<u32> {
    world
        .told::<crate::game::combat::projectile_manager::StuckRemoval>()
        .into_iter()
        .map(|r| r.target)
        .collect()
}

/// `0x006AB100` (the corpse test of the on-unequip `0x006C19F0`, whose weapon-style recompute
/// `0x006B8D40` it skips): the creature is dead (vtable `+0x1D0`, `IsDead` `0x006A3660`: health at
/// or below 0, DAOLib dev/COMBAT.md), its body bag (`+0x790`) is a placeable whose vtable `+0x100(0)`
/// answers non-zero, and either the creature has loot (`0x006A90D0`, whose item test `0x006A4440` is
/// the item's byte +0x4B0, bDroppable: see `has_loot`) or the bag's inventory (`+0x678`) has items.
/// The `+0x100` (`CCPlaceable` `0x0074C720`) is column 0 of the bag's state (+0x658) in its state
/// controller (+0x654, `0x00A3BAE0`), 0 with no controller, and 0 for a 4 when +0x2C4 is set
/// (`placeable_action`).
fn keeps_style_on_unequip(world: &World, tables: &dyn Data, creature: u32) -> bool {
    loot::lootable_body_bag(world, tables, creature).is_some()
}
