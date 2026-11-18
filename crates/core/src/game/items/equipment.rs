//! An item equipped: the weapon sets and their slots, the stats an equipped item adds and takes off, the weapon style
//! and the hands, and the weapons' ammunition and projectiles.

use super::stacking::Merge;
use super::{
    BITM_BASE, EQUIP_EVENT_FLAG, EVENT_EQUIP, EVENT_UNEQUIP, ItemData, ItemTemplate, NO_AMMO, NO_CAN_ADD, NO_EVENTS,
    NO_MERGE, NO_NEW_MARK, NO_WRAPPER_CHECK, SLOT_BITE, SLOT_INVALID, SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO,
    TABLE_APPEARANCE, TABLE_AREA_DATA, TS_MATERIAL, WEAPON_SLOTS, active_set, hands_of, in_slot, resolve_set, stat_of,
    stats_of,
};
use crate::animation::character::{MODEL_KIND_S, get_model_kind};
use crate::game::combat::attack::reach::RANGED_CAP;
use crate::math::Vec3;
use crate::scripting::commands::names::{GET_WEAPON_ATTACK_RATING, GET_WEAPON_BASE_DAMAGE};
use crate::world::World;
use crate::world::game::Data;

/// `CanEquipItemInSlot`'s answers (its reason byte).
pub(crate) const EQUIP_NO: u8 = 0;
pub(crate) const EQUIP_OK: u8 = 1;
pub(crate) const EQUIP_UNUSABLE: u8 = 2;
/// The ability a party member needs to hold a heavy one-hander in the off hand (0xBDC, 0x006AF630).
pub(crate) const HEAVY_OFF_HAND_ABILITY: i32 = 3036;
/// The slots an `Equipment` adds (0x00798C60 loops 0 to 0x14).
pub(super) const EQUIPMENT_SLOTS: i32 = 20;
/// The weapon sets a creature's equipment has (`Equipment::GetSetCount` 0x007977B0 of a creature's two sets): a switch to
/// one not below it returns at once (`SwitchToSet` 0x0079780C).
const WEAPON_SET_COUNT: i32 = 2;
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::properties::MODIFIER;
use crate::world::state::object::ObjectType;

/// bitm_base's Type: a melee weapon, a shield, a staff, ammunition.
const TYPE_MELEE: i32 = 2;
const TYPE_SHIELD: i32 = 3;
const TYPE_STAFF: i32 = 5;
pub(crate) const TYPE_AMMO: i32 = 7;

/// script.ldf's `EVENT_TYPE_TRAINING_UNEQUIP` (0x42E) and `EVENT_TYPE_TRAINING_EQUIP` (0x42F): the training events
/// `CCCreature::Unequip` (0x006B788D) and `CCCreature::Equip` (0x006BCBA4) send with the slot.
const TRAINING_UNEQUIP: i32 = 0x42E;
const TRAINING_EQUIP: i32 = 0x42F;

/// `CCCreature::SetAppearance` (0x006C1400) as its script and creation callers reach it: unforced, with no copy kept (its second
/// argument 0, 0x006C15E3) and its third 0 (0x006C1484), so the creature's appearance is set and its model built again.
/// `changed` is the function's compare (0x006C1458 to 0x006C147F): the appearance given has another row (+0x58) or gender
/// (+0x50) than the creature's own (+0x7B0), which the caller has worked out as it wrote the new one.
/// - The creature is filed under LOD class 1 (+0x240 at 0x006C1551), changed or not.
/// - A changed appearance has the stats' modal check as for a shapechange (`CheckModalAbilities(0, 0, 1)` 0x0071DEE0 at
///   0x006C1591, the force byte clear), the projectiles stuck in it removed (0x00679A00 at 0x006C15AA) and its visual effects
///   stopped (slot 0x8C at 0x006C15B9, `CCCreature::RemoveVisualEffects` 0x006A9460: `StopAllEffectVisuals` 0x007A0750 for its
///   holder), which the rebuild's apply of its effects starts again ([`build_model`]).
/// - Then `BuildModel` (0x006BDC70 at 0x006C16B8) with the change.
///
/// Left, the host's: the scene control (`SetSceneControlled(1)` 0x00698E50 at 0x006C149C, which
/// [`crate::world::objects::scene::scene_controlled_list`] derives for every creature), the first model level of a model that has none yet
/// (0x006C14AB to 0x006C154A, the band pass's), the model's load callback (0x006C1565), the selection ring put back to row 0
/// (`SetSelectionVfx(0, 0)` 0x006A5F90 in 0x006A9460, render/vfx/rings.rs), the held items' models reloaded (0x006A0710) and
/// the weapon trees of a creature that is no combat humanoid (`AddWeaponAnimationTrees(2)` 0x006B8E70 at 0x006C15DE, in
/// [`crate::animation::trees::built_trees`]). Not reached: the creature that may not build its model (+0x7B4) or has no
/// animation base (0x006C1452), which the script world does not hold; the forced call and the kept copy (their callers,
/// `ForScript_LoadItemsFromTemplate` 0x006C1E30, `ForScript_PreloadCharGen` 0x007C0480 and the binds of a cut and a dialogue,
/// are not this path). A third argument set (`SetItemHeraldry` 0x0065D7D0, PUSH 0x1 at 0x0065D87E, and the equip handlers
/// `OnItemEquipped` 0x006C16E0 and `OnItemUnequipped` 0x006C19F0 for the weapon slots 0, 1 and 2) goes straight to
/// `BuildModel` (JZ at 0x006C1492 to 0x006C1693) and is [`build_model`] alone where they call it; the equip handlers' other
/// slots pass 0 with the creature's own appearance and call this, unchanged.
pub(crate) fn set_appearance(f: &mut Functions<'_>, creature: u32, changed: bool) {
    let Some(c) = f
        .game
        .world
        .get_mut(creature)
        .filter(|o| o.kind == ObjectType::Creature)
    else {
        return;
    };
    c.lod_class = crate::rendering::model_lod_level::LOD_CLASS_LEFT; // 0x006C1551
    if changed {
        crate::game::combat::modal::check_modal_abilities(&mut f.game, creature, false, 0, true); // CALL 0x0071DEE0 at 0x006C1591
        f.remove_projectiles_stuck_in(creature); // CALL 0x00679A00 at 0x006C15AA
        crate::game::effects::stop_all_effect_visuals(f.game.world, creature); // slot 0x8C at 0x006C15B9
    }
    build_model(f, creature, changed); // CALL 0x006BDC70 at 0x006C16B8
}

/// What `CCCreature::BuildModel` (0x006BDC70) does for effects, reached from `CCCreature::SetAppearance` (0x006C1400, CALL at
/// 0x006C16B8): for an appearance whose model kind is not [`MODEL_KIND_S`] (`CAppearance::GetModelKind(0)` 0x007490D0,
/// 0x006BDD55) and that is a combat humanoid (`CAppearance::IsCombatHumanoid` 0x0069F030, 0x006BDD61), both read of the
/// appearance being built, which its callers have already given the creature, `ReapplyGoreThreshold` (CALL at 0x006BDD7E, 0x006B19B0:
/// the hand items' effects removed and applied again, `reapply_hand_item_effects`), and, only where its third argument is set
/// (`changed`, tested at 0x006BE004), the creature's and its items' effects applied again in any mode but loading
/// (`build_model_effects`, CALLs at 0x006BE0AF and 0x006BE0F0). `SetAppearance` gives that argument 1 for a forced call or an appearance
/// whose row (+0x58) or byte +0x50 (the gender) is not the creature's own (0x006C147F), 0 otherwise. `OnItemEquipped` and
/// `OnItemUnequipped` pass the creature's own appearance object (`*(this + 0x7B0)`, 0x006C16E0, 0x006C19F0) and force 0, so for them
/// it is 0 and the creature's effects are not applied again by the rebuild (an item outside the hand slots has its own at 0x006C1864),
/// as for a script's heraldry, race or material type (0x0065D7D0, 0x0065A600, 0x00756540); a script's change of the appearance type or
/// of the gender (0x00674C80, 0x0065A470) passes a new appearance, 1 where its row or gender differs. Left: the rebuild's conditions that
/// depend on the model the host holds (`SetAppearance` answers at once where the creature may not build its model, +0x7B4, or has
/// no animation base). `BuildModel`'s head (0x006BDCD0 to 0x006BDD2B, the model's place and facing put into the animation base) and the
/// trees' load (the test at 0x006BDDEB) are the host's.
///
/// The changed branch (0x006BE004) goes in the exe's order: the sound set ([`crate::world::creature::set_sound_set::rebuild_sound_set`],
/// 0x006BE00E to 0x006BE08F, the copy's row against the row it was made with, the creature's original appearance), the effects
/// (0x006BE094 to 0x006BE0F9), the melee rings made again, empty, from the new appearance's rows (`CreateMeleeRings` 0x006AC2A0 at 0x006BE1E6), and for a
/// humanoid (`ForScript_IsHumanoid` 0x006A25A0 at 0x006BE1ED, over the appearance just
/// copied in) `RefreshWeaponStyleTrees` (0x006B8D40 at 0x006BE1F8: the weapon set record and style chosen again,
/// [`Functions::recompute_weapon_style`], which tests the humanoid itself). The trees that follow it
/// (`AddWeaponAnimationTrees(0)`, `UpdateWeaponTrees(0, 0)`) and the body overlay's ask are in the set the host builds
/// ([`crate::animation::trees::built_trees`]). An unchanged rebuild (an equip's, a heraldry's, a material's, a race's) jumps
/// past all of it (the JZ at 0x006BE008): the sound set and the style stay what they were.
pub(crate) fn build_model(f: &mut Functions<'_>, creature: u32, changed: bool) {
    let humanoid = f.game.tables.zip(f.game.world.get(creature)).is_some_and(|(data, o)| {
        o.kind == ObjectType::Creature
            && get_model_kind(data, o.appearance) != MODEL_KIND_S
            && crate::animation::trees::AppearanceTrees::of(data, o.appearance).is_combat_humanoid()
    });
    if humanoid {
        crate::game::effects::hand_items::reapply_hand_item_effects(&mut f.game, creature);
    }
    let Some(original) = f
        .game
        .world
        .get(creature)
        .filter(|o| changed && o.kind == ObjectType::Creature)
        .map(|o| o.creature.original_appearance.unwrap_or(o.appearance))
    else {
        return;
    };
    crate::world::creature::set_sound_set::rebuild_sound_set(f.game.world, f.game.tables, creature, original); // 0x006BE00E to 0x006BE08F
    crate::game::effects::hand_items::build_model_effects(&mut f.game, creature);
    crate::game::combat::melee_ring::create_melee_rings(f.game.world, f.game.tables(), creature); // CALL 0x006AC2A0 at 0x006BE1E6
    f.recompute_weapon_style(creature); // CALL 0x006B8D40 at 0x006BE1F8
}

impl Functions<'_> {
    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): a humanoid (`ForScript_IsHumanoid` 0x006A25A0, its apr_base
    /// `CombatModelTree` naming "combat_humanoid", 0x006A2ADE) whose main hand of the active set holds an item (0x006A2AF6) of
    /// bitm_base `Type` 6, a bow or crossbow (0x006A2B26), or 5, a staff (0x006A2B37). The type is read into a zero, so an item
    /// with no such cell, or no tables at all (`g_rules` null, 0x006A2B04), is none.
    pub(crate) fn has_ranged_weapon(&self, creature: u32) -> bool {
        if !crate::game::combat::attack::deathblow_start::combat_humanoid(self.game.world, self.game.tables(), creature)
        {
            return false;
        }
        let Some(main) = in_slot(
            self.game.world,
            creature,
            SLOT_MAIN,
            active_set(self.game.world, creature),
        ) else {
            return false;
        };
        // `HasRangedWeapon` 0x006A2AD0: 0x006A2B23 `CMP EAX, 0x6`, 0x006A2B2F `CMP EAX, 0x5`.
        matches!(self.base_column(main, "Type").unwrap_or(0), 5 | 6)
    }

    /// The range of a creature's ranged attack as `Commands::AttackStart` (0x00742FD0) builds its approach: none where it has
    /// no ranged weapon (0x0074304B `HasRangedWeapon`, 0x00743057 the melee branch); else the main hand's bitm_base `Range`
    /// (0x0074307E with an item, `CRules::GetFloat` over the default), 65505 where it has none (the float at 0x00B07ECC, loaded
    /// at 0x0074305D), capped at 60 m (`ClampReach60` 0x0069F330).
    pub(crate) fn ranged_attack_range(&self, creature: u32) -> Option<f32> {
        if !self.has_ranged_weapon(creature) {
            return None;
        }
        let main = in_slot(
            self.game.world,
            creature,
            SLOT_MAIN,
            active_set(self.game.world, creature),
        );
        // 0x0074305D: the default range, the float at 0x00B07ECC.
        let range = main.and_then(|m| self.base_float(m, "Range")).unwrap_or(65505.0);
        Some(range.min(RANGED_CAP))
    }

    /// The bitm_base `Type` of the main hand's weapon of the active set (item +0x6E0): 5 staff, 6 bow or crossbow.
    pub(crate) fn main_hand_type(&self, creature: u32) -> Option<i32> {
        let main = in_slot(
            self.game.world,
            creature,
            SLOT_MAIN,
            active_set(self.game.world, creature),
        )?;
        self.base_column(main, "Type")
    }

    /// The prj_base row of the projectile a creature's weapon shoots (`0x006B6FF1..0x006B709B`, DAOLib dev/COMBAT.md "A
    /// shot's projectile"): bitm_base's `Projectile` of the base item of the item in RANGEDAMMO (slot 2) of the
    /// active set, replaced by the main hand's local `PROJECTILE_OVERRIDE` where that is not 0, and read only where
    /// there is an ammunition item. The weapon's own `Projectile` is never read. None for no ammunition or a row of 0
    /// (the shot goes straight to its impact). The slot is the engine's own to fill ([`Self::default_ammo`]).
    pub(crate) fn weapon_projectile(&self, creature: u32) -> Option<i32> {
        let set = active_set(self.game.world, creature);
        let ammo = in_slot(self.game.world, creature, SLOT_RANGEDAMMO, set)?;
        let mut row = self.base_column(ammo, "Projectile").unwrap_or(0);
        let local = in_slot(self.game.world, creature, SLOT_MAIN, set)
            .and_then(|main| self.game.world.get(main))
            .and_then(|o| o.locals.ints.get("PROJECTILE_OVERRIDE").copied())
            .unwrap_or(0);
        if local != 0 {
            row = local;
        }
        (row > 0).then_some(row)
    }

    /// The projectile row of an ability's launch: a weapon's (an archer's shot, `abi_base` `Flags` bit 0,
    /// `0x006B71B8`) or the ability's own `Projectile` (`ability.projectile`), 0 for none.
    pub(crate) fn ability_projectile(&self, caster: u32, ability: &crate::game::combat::ability::AbilityRow) -> i32 {
        if ability.flags & 1 != 0 {
            self.weapon_projectile(caster).unwrap_or(0)
        } else {
            ability.projectile
        }
    }

    /// The ammunition of a load: made ammunition is never saved, and Paragon's restore puts a saved item in its slot
    /// without the equipment's add, so the add's ammunition step ([`Self::equipment_on_item_added_ammunition`]) is run
    /// here for each item the set holds, in the slots' order. Not run on a weapon set's switch: each set keeps its own.
    pub(crate) fn default_ammo(&mut self, creature: u32, set: i32) {
        let set = resolve_set(self.game.world, creature, set);
        for slot in WEAPON_SLOTS {
            if let Some(item) = in_slot(self.game.world, creature, slot, set) {
                self.equipment_on_item_added_ammunition(creature, item, set);
            }
        }
    }

    /// The end of `Equipment::OnItemAdded` (0x00797D10), run for every item added to a creature's equipment, in the
    /// active set or a stowed one: the added item's bitm_base `Ammo` (0xE6203B7E, 0x00797DA1) is asked, and where it is
    /// not 0 and the set's RANGEDAMMO is empty or holds another base item (`GetItemAt` 0x00761260 at 0x00797DD3, the
    /// compare at 0x00797DE7), `MakeAmmunition(ammo, item, set)` (0x006A0750, CALL at 0x00797DF4) runs. The launcher is
    /// the item just added, whatever the main hand holds. Nothing is taken off first: the made ammunition's own equip
    /// moves whatever was there out, so ammunition the slot refuses leaves the old item in place.
    ///
    /// Not ported: the equipment with no owning creature (0x00797D1C: Paragon's equipment is the creature's own maps); the
    /// dirty byte (0x00797DFB: the exe's bookkeeping, no rule reads it).
    fn equipment_on_item_added_ammunition(&mut self, creature: u32, item: u32, set: i32) {
        let ammo = self.base_column(item, "Ammo").unwrap_or(0);
        if ammo != 0
            && in_slot(self.game.world, creature, SLOT_RANGEDAMMO, set)
                .and_then(|a| crate::game::items::inventory::item(self.game.world, a))
                .is_none_or(|a| a.base_item != ammo)
        {
            self.make_ammunition(ammo, item, creature, set);
        }
    }

    /// `CCCreature::MakeAmmunition(ammo base item, launcher, set)` (0x006A0750): nothing under the global flag 0x200
    /// (0x006A0795). Else an item of the base item, marked made (+0x5D0) and not droppable (+0x4B0 cleared, so a corpse's
    /// made ammunition is no loot for `HasLootableItems` 0x006A90D0 and makes no body bag, #320). Where the base item's
    /// bitm_base `DefaultResource` names a template (0x006A0832; the arrows' `gen_im_arrow`, the bolts' `gen_im_bolt`), that
    /// `.uti` is loaded over it (`CCItem::LoadTemplate` 0x00755820 through slot 0x1C0, no tag given): the item's fields are
    /// those of any item made from the template (the .uti's fields through `CCItem::ReadFields` 0x007572D0 and
    /// `CCObject::ReadFields` 0x0069AAD0: its tag, its TemplateResRef, its properties); that load writes no +0x5D0, and
    /// its Droppable read (0x0075789D) defaults to 0, which no .uti of the install sets, so the item stays made and not
    /// droppable. Then its variation: where the launcher's bitm_base `Variation_Worksheet` names a
    /// table (0x006A088D), that table's `DefaultAmmoVariation` at the launcher's variation row, 1 where the cell is not
    /// there (0x006A08A3): the quiver its back shows. Last it is equipped in the set's RANGEDAMMO through `CCCreature::Equip`
    /// with the global flags as they are (0x006A08D3, no 0x100), so the equipment's `CanEquipItemInSlot` is asked and
    /// ammunition the creature may not use is not equipped. The exe ignores `Equip`'s answer (0x006A08D3 is followed by the
    /// end, 0x006A08EC): the item made is left unheld, held by no one and in no area, neither destroyed nor put anywhere.
    fn make_ammunition(&mut self, base_item: i32, launcher: u32, creature: u32, set: i32) {
        if self.game.world.inventory_flags & NO_AMMO != 0 {
            return;
        }
        let resource = self
            .game
            .tables
            .and_then(|d| d.m2da_string(BITM_BASE, "DefaultResource", base_item, ""))
            .unwrap_or_default();
        // The template's load over the item (0x006A0855).
        let loaded = if resource.is_empty() {
            None
        } else {
            self.make_item(&resource)
        };
        let id = loaded.unwrap_or_else(|| {
            let id = self
                .game
                .world
                .add(ObjectType::Item, "", "", OBJECT_INVALID, Vec3::ZERO);
            let data = ItemData::of(&ItemTemplate {
                base_item,
                stack: 1,
                ability: -1,
                ..ItemTemplate::default()
            });
            if let Some(o) = self.game.world.get_mut(id) {
                o.item = Some(data);
            }
            id
        });
        let launcher_row = crate::game::items::inventory::item(self.game.world, launcher).map_or(0, |i| i.variation);
        // A worksheet that names no table leaves the item's variation as it was made (`FindTable` null, the jump at
        // 0x006A088D); a table without the cell gives 1 (the default set at 0x006A08AA).
        let variation = self.base_column(launcher, "Variation_Worksheet").and_then(|sheet| {
            let data = self.game.tables?;
            data.m2da_rows(sheet, "")?;
            Some(
                data.m2da_int(sheet, "DefaultAmmoVariation", launcher_row, "")
                    .unwrap_or(1),
            )
        });
        if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, id) {
            i.made = true;
            i.droppable = false;
            if let Some(v) = variation {
                i.variation = v;
            }
        }
        self.equip(creature, id, SLOT_RANGEDAMMO, set);
    }

    /// Whether an item is the engine's made ammunition.
    pub(crate) fn is_made(&self, item: u32) -> bool {
        crate::game::items::inventory::item(self.game.world, item).is_some_and(|i| i.made)
    }

    /// A weapon shot's Projectile Fire (`0x006985A0` after `0x006AFA40`, weapon path only), `CCCreature::ConsumeAmmunition` (0x006A6740): only a real (not made, `+0x5D0` 0x006A6761)
    /// ammunition item in RANGEDAMMO with a `Projectile` (column `0x15032bb`, nonzero, 0x006A67D6) is touched: one is taken
    /// (`ForScript_RemoveItem` count 1 as `remove_item`: a copy of one split off a larger or infinite stack, else the whole
    /// item, the removed item deleted on success through its deleting destructor, 0x006A680C, which `World::destroy` is
    /// here: Paragon has one destroy) and, only if RANGEDAMMO is then
    /// empty (0x006A6821) and the launcher in the main hand has an `Ammo` item, ammunition is made
    /// (`MakeAmmunition`). With the slot empty, holding made ammunition or an item with no `Projectile` nothing happens.
    pub(crate) fn shot_fired(&mut self, creature: u32) {
        let set = active_set(self.game.world, creature);
        // An empty RANGEDAMMO ends the call (`JZ` 0x006A678E), as do made ammunition (`JNZ` 0x006A67A1) and an item with no
        // `Projectile` (0x006A67D6): the ammunition is made again only after a removal, never on its own.
        let Some(ammo) = in_slot(self.game.world, creature, SLOT_RANGEDAMMO, set) else {
            return;
        };
        if self.is_made(ammo) || self.base_column(ammo, "Projectile").unwrap_or(0) == 0 {
            return;
        }
        // `ForScript_RemoveItem(ammo, 1)` (CALL 0x00762100 at 0x006A67E4) and the moved item deleted (0x006A680C): the
        // holder's `ItemLocation::Remove` (0x007619E0) splits one off a larger stack, or one off an infinite stack (+0x650)
        // leaving it whole, else takes the whole item, as `remove_item` does.
        self.remove_item(ammo, 1);
        // The launcher in the main hand and its `Ammo` column (`0xe6203b7e`), only where the
        // slot is empty after the removal (`JNZ` 0x006A6821 leaves a stack with ammunition left alone) and displacing none.
        if in_slot(self.game.world, creature, SLOT_RANGEDAMMO, set).is_none()
            && let Some(main) = in_slot(self.game.world, creature, SLOT_MAIN, set)
        {
            let want = self.base_column(main, "Ammo").unwrap_or(0);
            if want != 0 {
                self.make_ammunition(want, main, creature, set);
            }
        }
    }

    /// The made ammunition of a creature's weapon set destroyed (`CCCreature::DestroyMadeAmmo` 0x006A5CD0): out of its slot,
    /// no event but UNEQUIP. Nothing under the global flag 0x200 (0x006A5D0E), the flag a weapon-set switch holds, so made
    /// ammunition stays in its slot then.
    pub(super) fn destroy_made_ammo(&mut self, creature: u32, set: i32) {
        if self.game.world.inventory_flags & NO_AMMO != 0 {
            return;
        }
        if let Some(ammo) = in_slot(self.game.world, creature, SLOT_RANGEDAMMO, set)
            && self.is_made(ammo)
        {
            self.remove_and_destroy(ammo);
        }
    }

    /// `Equipment::OnItemRemoved` (0x00797E20), the equipment's remove callback, run for an item [`Self::detach`] took off a
    /// creature: `slot` the slot it left in the active set, `set` the weapon set it left (none for an item not worn). Where it
    /// left the active set (the record's set, or the active one for a set not below `GetSetCount`, against the attribute at
    /// 0x00797E53), the rest of `OnItemUnequipped` (0x006C19F0, CALL at 0x00797E67; its stats already off,
    /// [`Self::remove_stats`]), UNEQUIP and all; then, for a launcher (bitm_base `Ammo`, column 0xE6203B7E, not 0:
    /// `CRules::GetInt` at 0x00797E91), the set's made ammunition destroyed (`DestroyMadeAmmo` 0x006A5CD0, CALL at 0x00797EA1),
    /// after the UNEQUIP, so its handler still sees the ammunition in RANGEDAMMO.
    ///
    /// The record's byte +0x30, which skips the on-unequip (0x00797E57), is set by `ItemLocation::Remove` (0x00761AB6) alone,
    /// for a part split off a stack: the stack stays in its slot and the record's item is the copy. [`Self::take_count`] hands
    /// that copy here with no `slot` and the stack's `set`, so the ammunition step alone runs for it (0x00797E6C on).
    ///
    /// Not ported: the equipment with no owning creature (0x00797E29: Paragon's equipment is the creature's own maps); the
    /// dirty byte (0x00797EA8: the exe's bookkeeping).
    pub(super) fn equipment_on_item_removed(&mut self, creature: u32, item: u32, slot: Option<i32>, set: Option<i32>) {
        if let Some(slot) = slot {
            self.equip_event(EVENT_UNEQUIP, creature, item, slot); // CALL 0x006C19F0 at 0x00797E67
        }
        if let Some(set) = set
            && self.base_column(item, "Ammo").unwrap_or(0) != 0
        {
            self.destroy_made_ammo(creature, set); // CALL 0x006A5CD0 at 0x00797EA1
        }
    }

    /// The weapon set an equipped item is in.
    pub(super) fn set_of(&self, creature: u32, item: u32) -> Option<i32> {
        let o = self.game.world.get(creature)?;
        if o.equipped.values().any(|i| *i == item) {
            return Some(active_set(self.game.world, creature));
        }
        o.weapon_sets
            .iter()
            .find(|(_, i)| **i == item)
            .map(|((set, _), _)| *set)
    }

    /// `CCItem::GetPiercingType` (0x007532A0): bitm_base's (table 6) PiercingType of the item's base item (+0x464), 0 where
    /// the row has no such cell or there are no rules (0x007532AE, 0x007532AB: `CRules::GetInt` 0x00A2CCC0 writes only a cell
    /// it finds).
    pub fn get_piercing_type(&self, item: u32) -> i32 {
        self.base_column(item, "PiercingType").unwrap_or(0)
    }

    /// [`Self::get_piercing_type`] of the item in a creature's main hand (1 blade, 2 blunt: the deathblow's weapon key,
    /// `0x00745F11` to `0x00745F3A`); none for an empty hand.
    pub(crate) fn main_hand_piercing(&self, creature: u32) -> Option<i32> {
        let main = in_slot(
            self.game.world,
            creature,
            SLOT_MAIN,
            active_set(self.game.world, creature),
        )?;
        Some(self.get_piercing_type(main))
    }

    /// `GetWeaponAttackRating` (693), `GetWeaponBaseDamage` (699) and
    /// `GetWeaponArmorPenetration` (703), which share `0x0066A3B0` (DAOLib dev/ITEMS.md, read): the
    /// weapon in the hand (1 the main, else the off hand), one bitm_base column at its base item:
    /// CombatRating, BaseDamage, and `ArmourPenetration`, a column bitm_base does not have, so
    /// always 0. No material, no attributes; 0 for no weapon. Seen in play (Eluvian, 2026-10-18:
    /// Valor's longsword 2, 7 and 0, his kite shield 0 and 0, a dagger 1.5 and 1).
    pub(crate) fn weapon_column(&self, creature: u32, main_hand: bool, command: u16) -> f32 {
        let slot = if main_hand { SLOT_MAIN } else { SLOT_OFFHAND };
        let Some(weapon) = in_slot(self.game.world, creature, slot, -1) else {
            return 0.0;
        };
        match command {
            GET_WEAPON_ATTACK_RATING => self.base_float(weapon, "CombatRating").unwrap_or(0.0),
            GET_WEAPON_BASE_DAMAGE => self.base_column(weapon, "BaseDamage").unwrap_or(0) as f32,
            _ => self.base_float(weapon, "ArmourPenetration").unwrap_or(0.0),
        }
    }

    /// `ScaleEquippedItems` (386, `0x006664D0` to `0x006A88F0`), read in the exe by lib-agent-2
    /// (2026-10-18, lib-agent-2-scalepass.md): nothing for anything not a creature, for a level 0
    /// once the creature's ItemsScaled is set (`+0xCC4`, which the spawn's call sets), for a
    /// non-combatant (its Combatant, `+0xBD4`) or a party member. Else ItemsScaled is set, before
    /// any item is looked at; a level 0 or less takes the area's areadata `TargetLevel` (table
    /// 225, the area's AREA_ID row; -1 where it cannot be read), and does nothing where the area
    /// has no AREA_ID. The column is level / 3 (signed, toward zero), ts_material's
    /// `Material<column + 1>`; a column outside 0 to 7 (a level of 24 or more, or -3 or less)
    /// ends the call. Each item in slots 0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12 and 13 of the active
    /// set (not the cloak, nor Shale's or the dog's) whose bitm_base `ShowMaterial` is set and
    /// whose MaterialProgress is not 0 takes that cell's material, a 0 or unread cell skipping
    /// it, by `SetItemMaterialType` even where the material is the same (its stats off and on).
    pub(crate) fn scale_equipped_items(&mut self, creature: u32, level: i32) {
        let Some(o) = self.game.world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
            return;
        };
        if (o.creature.items_scaled && level == 0)
            || o.state.get("combatant").copied().unwrap_or(0) != 0
            || crate::game::party::membership::in_party(self.game.world, creature)
        {
            return;
        }
        let area = o.area;
        if let Some(o) = self.game.world.get_mut(creature) {
            o.creature.items_scaled = true;
        }
        let area_id = self
            .game
            .world
            .get(area)
            .and_then(|a| a.locals.ints.get("AREA_ID").copied())
            .unwrap_or(0);
        if area_id == 0 && level <= 0 {
            return;
        }
        let Some(data) = self.game.tables else { return };
        let level = if level > 0 {
            level
        } else {
            data.m2da_int(TABLE_AREA_DATA, "TargetLevel", area_id, "").unwrap_or(-1)
        };
        let column = level / 3;
        if !(0..8).contains(&column) {
            return;
        }
        for slot in [0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12, 13] {
            let Some(item) = in_slot(self.game.world, creature, slot, -1) else {
                continue;
            };
            let progression =
                crate::game::items::inventory::item(self.game.world, item).map_or(0, |i| i.material_progress);
            // `CCItem::GetShowMaterial` (0x00752C80): the item's +0x6E4, bitm_base's `ShowMaterial`.
            if self.base_column(item, "ShowMaterial").unwrap_or(0) == 0 || progression == 0 {
                continue;
            }
            let material = data
                .m2da_int(TS_MATERIAL, &format!("Material{}", column + 1), progression, "")
                .unwrap_or(0);
            if material != 0 {
                self.set_material(item, material);
            }
        }
    }

    /// `GetItemStat` of an item; 0 for no item or no tables.
    pub(crate) fn item_stat(&self, item: u32, stat: i32) -> f32 {
        match (
            self.game.tables,
            crate::game::items::inventory::item(self.game.world, item),
        ) {
            (Some(data), Some(i)) => stat_of(data, i.base_item, i.material, stat),
            _ => 0.0,
        }
    }

    /// `CCCreatureStats::ApplyItemStats` (0x0071B3C0) with the scale 1: each of an equipped item's stats ([`stats_of`])
    /// added to its wearer's property modifier by `AddModifier` (0x0071B2D0) with the flag 1 (`PUSH 0x1` at 0x0071B582), in
    /// itemstatdefines' order; what it added kept on the item.
    pub(super) fn add_stat_modifiers(&mut self, creature: u32, item: u32) {
        let (Some(data), Some(i)) = (
            self.game.tables,
            crate::game::items::inventory::item(self.game.world, item),
        ) else {
            return;
        };
        let stats = stats_of(data, i.base_item, i.material);
        for (p, v) in &stats {
            crate::world::creature::life::update_property_flagged(&mut self.game, creature, *p, MODIFIER, *v, true); // CALL 0x0071B5AC
        }
        if let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item) {
            i.applied = stats;
        }
    }

    /// `CCCreatureStats::ApplyItemStats` (0x0071B3C0) with the scale -1: takes off what [`Self::add_stat_modifiers`] put on,
    /// each by `AddModifier` (0x0071B2D0) with the flag 1, in the same order.
    pub(super) fn remove_stat_modifiers(&mut self, creature: u32, item: u32) {
        let applied =
            crate::game::items::inventory::item_mut(self.game.world, item).map(|i| std::mem::take(&mut i.applied));
        for (p, v) in applied.unwrap_or_default() {
            crate::world::creature::life::update_property_flagged(&mut self.game, creature, p, MODIFIER, -v, true); // CALL 0x0071B5AC
        }
    }

    /// An equipped item's stats and its own properties' effects (item_props.rs) on its wearer.
    pub(super) fn add_stats(&mut self, creature: u32, item: u32) {
        self.add_stat_modifiers(creature, item);
        self.apply_item_properties(creature, item);
    }

    /// Takes off what [`Self::add_stats`] put on, in the order of `CCCreature::OnItemUnequipped` (0x006C19F0): the effects the
    /// item made on its wearer first (`CCItem::RemoveCreatedEffects` 0x00757B90, CALL at 0x006C1A3E), then its stats
    /// (`CCCreatureStats::ApplyItemStats` 0x0071B3C0 with the scale -1, CALL at 0x006C1A5D).
    pub(super) fn remove_stats(&mut self, creature: u32, item: u32) {
        self.unapply_item_properties(creature, item); // CALL 0x006C1A3E
        self.remove_stat_modifiers(creature, item); // CALL 0x006C1A5D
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
    /// (+0x5D0, 0x006C1AF2), with the slot its only int (0x006C1B59). What comes before, the wearer cleared (0x006C1A28: the
    /// item is out of its slot, [`Self::wearer`](crate::game::items::item_props::wearer)) and the effects and stats off, is the removal's ([`Self::remove_stats`]).
    /// Left as for EQUIP: the attribute's slot +0x24 (0x006C1A37), `SetAppearance`'s weapon-slot byte (0x006C1A9A to
    /// 0x006C1AB9), the party's byte +0x4AA for the hero (0x006C1BD2) and the event's allocation (0x006C1B01).
    ///
    /// For EQUIP this is `OnItemEquipped` from 0x006C17F2 on, in the exe's order: the appearance's slot (0x006C1801), the
    /// weapon style and its trees (0x006C1808, 0x006C1812), the model's rebuild (`SetAppearance`, 0x006C1841), the wielded
    /// weapons (0x006C1850), the item's effects replayed or, in a weapon slot, its stealth and ghost treatments (0x006C1855),
    /// the passives for the weapon condition (0x006C18A8), then the event where the creature has type 11 enabled
    /// (`IsEventEnabled`, 0x006C18B1: the delivery's gate) and the item is not made ammunition (+0x5D0, 0x006C18C5). What comes
    /// before, the two-hander's unequips and the stats, is the move's ([`Self::equip_move`]); a load's on-equip has no stats to add.
    ///
    /// Left, having nothing to do here: the equipment attribute's slot +0x24 (0x006C17C5) is `Stub::ReturnZero` 0x004137B0 for
    /// a creature; `SetAppearance`'s weapon-slot byte (0x006C1837) only picks the model's scene control, LOD and load steps,
    /// the host's; the party's byte +0x4AA set for the hero (0x006C19C3) is read by the inventory screen's close alone
    /// (0x00731691, 0x00731A55) to draw and save the hero's portrait again, the host's interface; `ItemMove`'s destructor
    /// (0x006C1757, 0x006C17A1) and the event's allocation (0x006C18E0) are memory.
    pub(crate) fn equip_event(&mut self, kind: i32, creature: u32, item: u32, slot: i32) {
        // The weapon style is worked out again (`0x006B8D40`) by both handlers (`0x006C1808`, `0x006C1A8B`), but
        // the on-unequip of a corpse being looted skips it (`0x006C1A6F`). The appearance's part (`0x007489C0`, the
        // slot by `CAppearance::SlotOfInventorySlot` `0x007480D0`) and `CCCreature::SetAppearance`, the model rebuild's
        // other way to the style, sit in the same skipped block of `0x006C19F0`, so nothing recomputes it there.
        // The appearance's slot is written from the item on an equip (`SetSlotFromItem` 0x00748DA0, at 0x006C1801) and cleared
        // on an unequip (`ClearInventorySlot` 0x007489C0), the latter in the same skipped block as the rebuild.
        let (base_item, variation, heraldry, material) = crate::game::items::inventory::item(self.game.world, item)
            .map_or((0, 0, 0, 0), |i| {
                (i.base_item as u16, i.variation as u8, i.heraldry as u8, i.material)
            });
        if kind == EVENT_UNEQUIP {
            // The item's holder slot 0x18, `SEffectsHolder::RemoveAllEffects` 0x007A1710 (`CALL EDX` at 0x006C1A6B, after the
            // item's stats come off): its effects' remove handlers run and they stay on its record, the visuals stopped, for the
            // next equip's apply to make again ([`Self::replay_item_effects`]).
            crate::game::effects::suspend::remove_all_effects_keep(&mut self.game, item); // CALL EDX at 0x006C1A6B
        }
        if kind == EVENT_EQUIP {
            if let Some(o) = self.game.world.get_mut(creature) {
                o.creature
                    .slot_looks
                    .set_slot_from_item(slot, base_item, variation, heraldry, material);
            }
        } else if !self.keeps_style_on_unequip(creature)
            && let Some(o) = self.game.world.get_mut(creature)
        {
            o.creature.slot_looks.clear_inventory_slot(slot);
        }
        if kind != EVENT_UNEQUIP || !self.keeps_style_on_unequip(creature) {
            let stored = self.weapon_record(creature);
            self.recompute_weapon_style(creature);
            self.apply_equip_trees(kind, creature, item, stored);
            // `SetAppearance` with the creature's own appearance (unchanged), its third argument 1 for the weapon slots 0, 1
            // and 2 (0x006C1817 to 0x006C1829, 0x006C1A9A to 0x006C1AAC), which goes straight to `BuildModel` (0x006C1693),
            // and 0 for every other slot, which takes the whole of it.
            if matches!(slot, SLOT_MAIN | SLOT_OFFHAND | SLOT_RANGEDAMMO) {
                build_model(self, creature, false); // CALL 0x006BDC70 at 0x006C16B8
            } else {
                set_appearance(self, creature, false); // CALL 0x006C1400 at 0x006C1841, 0x006C1ABF
            }
            // `RefreshWieldedWeapons` (0x006A6640) follows the style in both handlers (0x006C1850, 0x006C1AC7), under the same gate.
            if let Some(o) = self
                .game
                .world
                .get_mut(creature)
                .filter(|o| o.kind == ObjectType::Creature)
            {
                crate::world::creature::drawn_weapons::refresh_wielded_weapons(o, slot);
            }
        }
        if kind == EVENT_EQUIP {
            // After the model's rebuild and the wielded weapons (0x006C1855, the weapon byte made at 0x006C1817 to 0x006C1829):
            // outside the weapons' slots (main hand, off hand, ranged) the item's effect record is replayed (holder slot 0x14
            // with 0, `SEffectsHolder::ApplyAllEffects` 0x007A17D0, CALL EDX at 0x006C1864); in them the item gets the stealth
            // and ghost treatments of a hand item (0x006C1881, 0x006C1893). Neither is inside the +0xC58 test that keeps a
            // loading creature's item stats off, so a load's on-equip does both.
            if WEAPON_SLOTS.contains(&slot) {
                crate::game::effects::hand_items::hand_item_equipped(&mut self.game, creature, item);
            } else {
                crate::game::effects::suspend::replay_item_effects(&mut self.game, item); // CALL EDX at 0x006C1864
            }
        }
        self.reapply_passives_for_weapons(creature); // CALL 0x006C18A8
        // The event is gated on the item's +0x5D0 (DAOLib dev/ITEMS.md, "EVENT_TYPE_EQUIP"): made ammunition raises none.
        if self.is_made(item) {
            return;
        }
        let mut e = EventData::new(kind);
        e.creator = creature;
        e.target = creature;
        e.data.set_objects(vec![item]);
        // EQUIP's int 1 is bit 7 of the global inventory flags (0x006C194B); UNEQUIP carries the slot alone (`OnItemUnequipped`
        // 0x006C19F0 sets int 0 at 0x006C1B59 and no int 1).
        e.data.set_ints(if kind == EVENT_EQUIP {
            vec![slot, i32::from(self.game.world.inventory_flags & EQUIP_EVENT_FLAG != 0)]
        } else {
            vec![slot]
        });
        if let Err(error) = self.run_on_object(creature, e) {
            self.game.print(format!("event {kind} of {creature}: {error}"));
        }
    }

    /// The weapon set record the creature's combat data holds (`CCCombatData` +0x1C).
    fn weapon_record(&self, creature: u32) -> crate::game::combat::combat_data::WeaponSet {
        self.game
            .world
            .get(creature)
            .map(|o| o.creature.combat.weapon_set())
            .unwrap_or_default()
    }

    /// The animation trees an item's equip or unequip asks of its wearer's animation set, as the handlers make the calls
    /// (`OnItemEquipped` 0x006C16E0 at 0x006C1808 and 0x006C1812, `OnItemUnequipped` 0x006C19F0 at 0x006C1A8B and 0x006C1A95):
    /// `RefreshWeaponStyleTrees` (0x006B8D40; `stored` is the record held before it) then `ApplyWieldModelTrees` (0x006B78D0)
    /// with kind 0 at an equip and 2 at an unequip. They queue as `ApplyAnimationTree` orders for the host that has the figure
    /// (the host of a creature drawn later builds its set from the equipment, `built_trees`); the body overlay's ask for an item
    /// with EquippableSlots bit 0x10 is left for it too.
    fn apply_equip_trees(
        &mut self,
        kind: i32,
        creature: u32,
        item: u32,
        stored: crate::game::combat::combat_data::WeaponSet,
    ) {
        use crate::animation::trees::{APPLY, AppearanceTrees, REMOVE, WieldModel, apply_wield_model_trees};
        use crate::world::properties::TreeOrder;
        let (Some(data), Some(base)) = (
            self.game.tables,
            crate::game::items::inventory::item(self.game.world, item).map(|i| i.base_item),
        ) else {
            return;
        };
        let Some(o) = self.game.world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
            return;
        };
        let humanoid = AppearanceTrees::of(data, o.appearance).is_combat_humanoid();
        let chosen = self.weapon_record(creature);
        let applied = apply_wield_model_trees(humanoid, &WieldModel::of(data, base));
        let tree_kind = if kind == EVENT_EQUIP { APPLY } else { REMOVE };
        let Some(o) = self.game.world.get_mut(creature) else {
            return;
        };
        for (kind, name) in crate::animation::trees::refresh_weapon_style_trees(humanoid, stored, chosen) {
            o.creature.tree_orders.push(TreeOrder::Apply {
                kind,
                name: name.to_owned(),
            });
        }
        for name in applied.trees {
            o.creature.tree_orders.push(TreeOrder::Apply { kind: tree_kind, name });
        }
        o.creature.wield_overlay_ask |= applied.ask_body_overlay;
    }

    /// Whether an item is two-handed: its bitm_base `EquippableSlots` is exactly 1, the main hand's
    /// bit alone, with no test of `Type` (`0x00A664C0`: the column at `0x00A66440` against
    /// `0x00A66470(0)`, DAOLib dev/ITEMS.md, "Read for DAOParagonEngine #169 (items)"). A bow,
    /// crossbow, greatsword, maul and battleaxe are; a staff whose slots word is 3 is not.
    pub(super) fn two_handed(&self, item: u32) -> bool {
        self.base_column(item, "EquippableSlots") == Some(1)
    }

    /// `CItem::IsHeavyOneHanded` (0x00A664E0): fits the main hand and the off hand alone (`EquippableSlots` is the
    /// mask of slot 0 and slot 1) and has bitm_base's `IsHeavy` (hash 0x89DE51F1) non-zero.
    fn heavy_one_handed(&self, item: u32) -> bool {
        self.base_column(item, "EquippableSlots") == Some(1 << SLOT_MAIN | 1 << SLOT_OFFHAND)
            && self.base_column(item, "IsHeavy").unwrap_or(0) != 0
    }

    /// `CCCreature::CanEquipItemInSlot` (0x006AF630; DAOLib dev/ITEMS.md), the test of the equipment's `CanAdd`
    /// (0x007970D0), of `FindLocationFor` (0x00797EC0) and of a template's `Equip_ItemList` (`LoadEquipItemList`
    /// 0x006BCD40): `EQUIP_NO` (0) where the slot is 255 or its bit (`1 << (slot & 31)`, the shift taking the slot's low
    /// five bits, 0x006AF660) is not in the item's `EquippableSlots` (a missing column reads as 0, 0x006AF664: no slot takes
    /// the item), or what is in that slot of the live (active) set is irremovable, or the item is two-handed and the off
    /// hand's is; `EQUIP_UNUSABLE` (2) where the creature cannot use the item (`CanUseItem`, 0x006AE8B0, always asked,
    /// 0x006AF6D3), or a heavy one-hander is for the off hand of a member of the party pool without the ability 3036
    /// (0xBDC) among its talents (`HasAbility(3036, 1)`, 0x006AF733, [`Self::has_heavy_off_hand_talent`]); else
    /// `EQUIP_OK` (1). Where no tables are at hand (a world driven without any), any slot takes the item.
    ///
    /// Not ported, there being nothing to port: the party is always there to ask (`GetParty` 0x006A2CC0 is null only
    /// with no game or party at all, 0x006AF6FC); `HasAbility` is called outside the pool too and its answer dropped
    /// (0x006AF738), a read with no effect; and the reason the exe writes through a pointer (0x006AF75C) is the value
    /// returned here, its bool being `== EQUIP_OK`.
    pub(crate) fn can_equip_item_in_slot(&mut self, creature: u32, item: u32, slot: i32) -> u8 {
        if slot == SLOT_INVALID {
            return EQUIP_NO;
        }
        if self.game.tables.is_some() {
            let mask = self.base_column(item, "EquippableSlots").unwrap_or(0);
            // `SHL EDX, CL` (0x006AF660) takes the low five bits of the count, as `wrapping_shl` does.
            if (mask as u32) & 1u32.wrapping_shl(slot as u32) == 0 {
                return EQUIP_NO;
            }
        }
        let irremovable = |f: &Self, slot: i32| {
            f.game
                .world
                .get(creature)
                .and_then(|o| o.equipped.get(&slot))
                .and_then(|&i| crate::game::items::inventory::item(f.game.world, i))
                .is_some_and(|i| i.irremovable)
        };
        if irremovable(self, slot) || (self.two_handed(item) && irremovable(self, SLOT_OFFHAND)) {
            return EQUIP_NO;
        }
        if !self.can_use_item(creature, item) {
            return EQUIP_UNUSABLE;
        }
        if self.heavy_one_handed(item)
            && slot == SLOT_OFFHAND
            && crate::game::party::membership::in_pool(self.game.world, creature)
            && !self.has_heavy_off_hand_talent(creature)
        {
            return EQUIP_UNUSABLE;
        }
        EQUIP_OK
    }

    /// `CCCreatureStats::HasAbility(3036, 1)` as `CanEquipItemInSlot` asks it (0x006AF733): the type given (1, pushed at
    /// 0x006AF72A) is taken as it is (`GetAbilityType` 0x00719990 reads abi_base only for a type of 0), so only the talents'
    /// list is searched (0x007199D0).
    fn has_heavy_off_hand_talent(&self, creature: u32) -> bool {
        self.game.world.get(creature).is_some_and(|o| {
            o.abilities
                .of_type(crate::game::abilities::held::AbilityType::Talent)
                .contains(&HEAVY_OFF_HAND_ABILITY)
        })
    }

    /// `Equipment::FindLocationFor` (0x00797EC0): the slot an item chooses for itself, the first of the equipment's
    /// `EQUIPMENT_SLOTS` (20, added by the constructor 0x00798C60) that is empty or holds a removable item (the byte at
    /// item +0x630) and that `CanEquipItemInSlot` (0x006AF630, use test and all, 0x00797EC0's call) takes; an irremovable item in the main
    /// hand that is two-handed also shuts the off hand, so the search goes on at slot 2. None where no slot fits (the exe's
    /// slot 255 and set -1). The slot comes with the equipment's active set.
    pub(crate) fn find_location_for(&mut self, creature: u32, item: u32) -> Option<(i32, i32)> {
        // The equipment's slots are those of its active set (`SlotItemLocation::ItemIn` 0x007F4EA0 asks no set), and the
        // record's set is that attribute (+0x10, read at 0x00797F2B).
        let set = active_set(self.game.world, creature);
        let mut slot = 0;
        while slot < EQUIPMENT_SLOTS {
            match in_slot(self.game.world, creature, slot, set) {
                Some(held)
                    if crate::game::items::inventory::item(self.game.world, held).is_some_and(|i| i.irremovable) =>
                {
                    if slot == SLOT_MAIN && self.two_handed(held) {
                        slot = SLOT_RANGEDAMMO;
                        continue;
                    }
                }
                _ => {
                    // `CanEquipItemInSlot` (0x006AF630) with its use test, as the exe's call at 0x00797F1A (flag 0).
                    if self.can_equip_item_in_slot(creature, item, slot) == EQUIP_OK {
                        return Some((slot, set));
                    }
                }
            }
            slot += 1;
        }
        None
    }

    /// The hands' weapons as the exe reads them for a choice by weapon (the active set's main and
    /// off hand, `0x007F4EA0`, set -1, the active one: the lookup `0x00797C00` replaces a set not
    /// below the count by the active): each as its bitm_base `Type` and
    /// whether its `EquippableSlots` is 1, the main hand's bit alone (`0x00A664C0`); none for an
    /// empty hand.
    pub(crate) fn hands(&self, creature: u32) -> (Option<(i32, bool)>, Option<(i32, bool)>) {
        hands_of(self.game.world, self.game.tables, creature)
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
    /// This reads the stored field (`0x006A3C30`: `creature+0xC60`, `+0x5C`); [`Self::recompute_weapon_style`]
    /// writes it at the exe's three call points. A corpse's unequip does not recompute it when the creature is dead
    /// and has a body bag (`+0x790`) with loot (`0x006A90D0`) or a non-empty inventory (`+0x678`) (`0x006AB100`,
    /// `0x006C1A6F`).
    pub(crate) fn weapon_style(&self, creature: u32) -> i32 {
        let Some(o) = self.game.world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
            return 0;
        };
        o.creature.combat.weapon_style().number()
    }

    /// `0x006B8D40`: the weapon style chosen again and stored (`0x007C3600`) when it differs. Its callers are three
    /// (DAOLib dev/ITEMS.md, "When it is recomputed"): `0x006BE1F8` (the animation player's setup, `0x006BDC70`, for a changed
    /// appearance only: [`build_model`]), the on-equip (`0x006C1808`) and the on-unequip (`0x006C1A8B`, not for a corpse
    /// being looted). A creature whose appearance fails the gate keeps what it had. There is no other writer and no
    /// per-frame recompute.
    pub(crate) fn recompute_weapon_style(&mut self, creature: u32) {
        let Some(o) = self.game.world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
            return;
        };
        let humanoid = self
            .game
            .tables
            .and_then(|d| d.m2da_string(TABLE_APPEARANCE, "CombatModelTree", o.appearance, ""))
            .is_some_and(|tree| tree.contains("combat_humanoid"));
        if !humanoid {
            return;
        }
        // `ChooseWeaponSetRecord` (0x007C3500): the record's id, and the style `SetWeaponSetRecord` (0x007C3600) makes of it.
        let (main, off) = self.hands(creature);
        let record = crate::game::combat::combat_data::WeaponSet::choose(main, off);
        if let Some(o) = self.game.world.get_mut(creature) {
            o.creature.combat.set_weapon_set(record);
        }
    }

    /// The changed appearance's projectiles (`CCCreature::SetAppearance` 0x006C1400, when the row or the gender differs or
    /// the call forces it, 0x006C1575): after the stats' modal check, every projectile stuck in the creature is removed
    /// (`CProjectileManager::RemoveProjectilesStuckInTarget` 0x00679A00 at 0x006C15AA), so a shapechanged creature's arrows
    /// vanish at once. The host removes them ([`crate::world::World::unstuck`]).
    pub(crate) fn remove_projectiles_stuck_in(&mut self, creature: u32) {
        if !self.game.world.unstuck.contains(&creature) {
            self.game.world.unstuck.push(creature);
        }
    }

    /// `0x006AB100` (the corpse test of the on-unequip `0x006C19F0`, whose weapon-style recompute
    /// `0x006B8D40` it skips): the creature is dead (vtable `+0x1D0`, `IsDead` `0x006A3660`: health at
    /// or below 0, DAOLib dev/COMBAT.md), its body bag (`+0x790`) is a placeable whose vtable `+0x100(0)`
    /// answers non-zero, and either the creature has loot (`0x006A90D0`, whose item test `0x006A4440` is
    /// the item's byte +0x4B0, bDroppable: see `has_loot`) or the bag's inventory (`+0x678`) has items.
    /// The `+0x100` (`CCPlaceable` `0x0074C720`) is column 0 of the bag's state (+0x658) in its state
    /// controller (+0x654, `0x00A3BAE0`), 0 with no controller, and 0 for a 4 when +0x2C4 is set
    /// (`placeable_action`).
    fn keeps_style_on_unequip(&self, creature: u32) -> bool {
        crate::game::items::loot::lootable_body_bag(self.game.world, self.game.tables, creature).is_some()
    }

    /// `CCCreature::Equip`: an item into a slot of a weapon set (255 lets the item choose: its
    /// first EquippableSlots slot free, else its first; -1 the active set). What the slot held
    /// goes to the inventory; in the active set a two-hander unequips the other hand (the on-equip's `CCCreature::Unequip`,
    /// 0x006C174E and 0x006C1798); a melee weapon, shield or staff
    /// clears the set's ammunition. In the active set the item's stats go on and EQUIP runs at
    /// once; in another set it waits there, with no stats and no EQUIP: the Equipment add callback
    /// (`0x00797D10`) runs the creature's on-equip for the active set alone, and only stores the
    /// item's location otherwise (DAOLib dev/ITEMS.md, "Read for DAOParagonEngine #169 (items)").
    /// A set of -1 (or any not below the set count) is the active one (`Equipment::AddAt` `0x00797AA0`, which sends the
    /// active set's add to the live slots and any other to that set's storage). A stowed set has the three weapon slots
    /// alone, so an item asked into another slot of it leaves its place and ends in no slot, the move done, with what
    /// the live slot holds left there.
    /// False where the creature or the item is not (the callers' lookups), or the slot does not take the item.
    ///
    /// The order is `CCCreature::Equip`'s (0x006BC7F0), under the global flags 0x52 for the whole call (no inventory events,
    /// no backpack limit, no new mark):
    /// 1. the ammunition step, before anything asks whether the slot takes the item (0x006BC863..0x006BC957): ammunition
    ///    that is not made destroys the set's made ammunition (`DestroyMadeAmmo` 0x006A5CD0), and a main hand item whose
    ///    bitm_base `Ammo` (0xE6203B7E) is 0 or another base item is unequipped (`CCCreature::Unequip` 0x006B7690), then the
    ///    off hand, read before it;
    /// 2. the move (0x006BC995): its slot chosen, refused or taken; an item already there is a move done with nothing moved;
    /// 3. after a move done (0x006BCA49), a melee weapon, shield or staff (bitm_base `Type` 2, 3, 5) unequips the set's
    ///    RANGEDAMMO unless it is made (0x006BCAB8..0x006BCB1C), after the new item's EQUIP; then, for a member of the active
    ///    party, the tutorial control's `SendEvent(0x42F, slot)` (0x006BCB41..0x006BCBA4);
    /// 4. moved or not, the stats' `UpdateQuickbarUsable` (0x0071D4A0).
    pub(crate) fn equip(&mut self, creature: u32, item: u32, slot: i32, set: i32) -> bool {
        if self
            .game
            .world
            .get(creature)
            .is_none_or(|o| o.kind != ObjectType::Creature)
            || crate::game::items::inventory::item(self.game.world, item).is_none()
        {
            return false;
        }
        self.with_flags(NO_EVENTS | NO_CAN_ADD | NO_NEW_MARK, |f| {
            let set = resolve_set(f.game.world, creature, set);
            // The ammunition step, at entry (0x006BC87F), ahead of the move's slot test.
            if f.base_column(item, "Type") == Some(TYPE_AMMO) && !f.is_made(item) {
                f.destroy_made_ammo(creature, set);
                if let Some(main) = in_slot(f.game.world, creature, SLOT_MAIN, set) {
                    let base = crate::game::items::inventory::item(f.game.world, item).map_or(0, |i| i.base_item);
                    let shoots = f.base_column(main, "Ammo").unwrap_or(0);
                    if shoots == 0 || shoots != base {
                        let off = in_slot(f.game.world, creature, SLOT_OFFHAND, set);
                        f.unequip(creature, main);
                        if let Some(off) = off {
                            f.unequip(creature, off);
                        }
                    }
                }
            }
            let moved = f.equip_move(creature, item, slot, set);
            if let Some(slot) = moved {
                if matches!(f.base_column(item, "Type"), Some(TYPE_MELEE | TYPE_SHIELD | TYPE_STAFF))
                    && let Some(ammo) = in_slot(f.game.world, creature, SLOT_RANGEDAMMO, set)
                    && !f.is_made(ammo)
                {
                    // After the move and the new item's EQUIP (0x006BCB26).
                    f.unequip(creature, ammo);
                }
                if crate::game::party::membership::in_party(f.game.world, creature) {
                    f.send_training_event(TRAINING_EQUIP, Some(u64::from(slot as u8)));
                }
            }
            crate::gui::quickbar::update_quickbar_usable(f, creature);
            moved.is_some()
        })
    }

    /// The move of [`Self::equip`] (`ItemLocation::MoveItemTo` 0x00762990, or `MoveItemToSlot` 0x00762C40 for slot 255): the
    /// slot the item went to, none where the move was refused.
    fn equip_move(&mut self, creature: u32, item: u32, slot: i32, set: i32) -> Option<i32> {
        let mask = self.base_column(item, "EquippableSlots");
        let active = active_set(self.game.world, creature);
        let (slot, set) = if slot == SLOT_INVALID {
            // The item chooses its slot (`MoveItem`'s 0x00762C40 through `Equipment::FindLocationFor` 0x00797EC0), whose
            // record carries the equipment's active set (0x00797F2B), not the set asked for.
            self.find_location_for(creature, item)?
        } else {
            // Where bitm_base is not at hand, any slot takes it.
            if mask.is_some_and(|m| !(0..32).contains(&slot) || m & (1 << slot) == 0) {
                return None;
            }
            (slot, set)
        };
        // `Equipment::AddAt` (0x00797AA0) hands an add whose set is not the active one to that set's own storage
        // (0x00797B20..0x00797B63), and an `EquipmentSet` has the three weapon slots alone (its constructor 0x0080D390): for any
        // other slot its lookup answers no item (`SlotItemLocation::GetItemAt` 0x007F5170, the slot not below its slot count)
        // and its placement writes nothing (`SlotItemLocation::SetItemAt` 0x007F5200, the slot not in its map). So such a
        // move is never one already there (`Equipment::SameKey` 0x007973A0: the sets differ), puts nothing out of the live
        // slot, and leaves the item out of its old place and in no slot, the move done.
        let no_slot = set != active && !WEAPON_SLOTS.contains(&slot);
        // Already there: the move is done with nothing moved (0x00762A62).
        if !no_slot && in_slot(self.game.world, creature, slot, set) == Some(item) {
            return Some(slot);
        }
        // `Equipment::CanAdd` (0x007970D0) asks `CanEquipItemInSlot` (0x006AF630, with the creature's use test) of the slot
        // before the item moves, unless the global flags hold 0x100 (the wrappers' bypass); `CCCreature::Equip` 0x006BC7F0
        // does not set it, so the inventory screen and EquipItem refuse an item the creature cannot use.
        if self.game.world.inventory_flags & NO_WRAPPER_CHECK == 0
            && self.can_equip_item_in_slot(creature, item, slot) != EQUIP_OK
        {
            return None;
        }
        let (from, was, was_set) = self.detach(item);
        self.equipment_on_item_removed(from, item, was, was_set);
        // Out of the party's pack: its OnItemRemoved takes the item's ability from the members.
        super::inventory::forget_party_item_ability(self.game.world, from, item); // CALL 0x006314C4
        if no_slot {
            // Nothing holds the item; the add's callback still runs its ammunition step for the set (0x00797D7E).
            self.equipment_on_item_added_ammunition(creature, item, set);
            return Some(slot);
        }
        if let Some(occupant) = in_slot(self.game.world, creature, slot, set) {
            if self.merged_into_occupant(creature, item, occupant, set) {
                return Some(slot);
            }
            self.displace(occupant);
        }
        let in_active = set == active;
        let o = self.game.world.get_mut(creature)?;
        if in_active {
            o.equipped.insert(slot, item);
        } else {
            o.weapon_sets.insert((set, slot), item);
        }
        let (area, position) = (o.area, o.position);
        if let Some(o) = self.game.world.get_mut(item) {
            o.area = area;
            o.position = position;
            if let Some(i) = &mut o.item {
                i.owner = creature;
            }
        }
        if in_active {
            // `CCCreature::OnItemEquipped` (0x006C16E0), which the equipment's add runs for the active set alone (0x00797D10),
            // the item already in its slot: a two-handed item has whatever the active set's off hand holds unequipped
            // (`CCCreature::Unequip` 0x006B7690, CALL at 0x006C174E), whatever slot it went to; then an item put in the off hand
            // has the active set's main hand unequipped where that is two-handed (CALL at 0x006C1798), read after the first.
            // A stowed set's item runs no on-equip, so nothing in that set is unequipped.
            if self.two_handed(item)
                && let Some(off) = in_slot(self.game.world, creature, SLOT_OFFHAND, active)
            {
                self.unequip(creature, off); // CALL 0x006C174E
            }
            if slot == SLOT_OFFHAND
                && let Some(main) =
                    in_slot(self.game.world, creature, SLOT_MAIN, active).filter(|m| self.two_handed(*m))
            {
                self.unequip(creature, main); // CALL 0x006C1798
            }
            // The item's stats and properties, outside a load (+0xC58 is 0: 0x006C17E4, 0x006C17ED); the rest of the on-equip,
            // from the appearance's slot (0x006C1801) to EQUIP, is [`Self::equip_event`]'s.
            self.add_stats(creature, item);
            self.equip_event(EVENT_EQUIP, creature, item, slot);
        }
        // The end of `Equipment::OnItemAdded` (0x00797D7E), for the active set and a stowed one alike.
        self.equipment_on_item_added_ammunition(creature, item, set);
        Some(slot)
    }

    /// The occupant's merge of `ItemLocation::Add` (0x00762240), which an equip is: unless the flags hold 0x1 (0x0076231D), an
    /// arriving item that stacks onto what the slot holds (`CanStack` 0x0076232E, `MergeStack` 0x0076233E), arrows equipped
    /// onto the same arrows, merges into it, and the move is done. Merged whole, the arriving item is destroyed (its slot
    /// 0x198 at 0x00762354); merged in part, the rest goes on the move's list of items put out (0x007623E1), which `Equip`
    /// moves into the backpack (0x006BCA5D, under the call's 0x10). Either way the equipment's hook is told of the stack with
    /// the record's merged byte set (0x0076235D, 0x007623D9), so it runs no on-equip (0x00797D4A: the stack is worn already)
    /// and only its ammunition step. Whether the item merged.
    fn merged_into_occupant(&mut self, creature: u32, item: u32, occupant: u32, set: i32) -> bool {
        if self.game.world.inventory_flags & NO_MERGE != 0 {
            return false;
        }
        match self.merge_stack(occupant, item) {
            Merge::Refused => return false,
            Merge::Whole => {
                self.game.world.destroy(item);
            }
            Merge::Part => {
                self.move_into(item, creature);
            }
        }
        self.equipment_on_item_added_ammunition(creature, occupant, set);
        true
    }

    /// `CCCreature::Unequip(item)` (0x006B7690) on `creature`, under the global flags 0x42 for the call (no inventory
    /// events, no new mark). The slot and set are the item's location's (0x006B7708): an equipped item's own, anything
    /// else 255 and -1, the active set (a backpack's key, `ListItemLocation::FindItemLocation` 0x007CAA00, writes slot 0xFF
    /// and set -1 at 0x007CAA3E, 0x007CAA45; no location leaves them so). Then:
    /// - made ammunition (+0x5D0, 0x006B773D): the set's made ammunition destroyed (`DestroyMadeAmmo` 0x006A5CD0), the
    ///   move done;
    /// - anything else moves into the creature's backpack (`MoveItemToSlot` 0x00762C40 to `MoveItemTo` 0x00762990), from
    ///   wherever it is: nothing asks that it is equipped, so an item in another holder, or already in the backpack (a
    ///   move done with nothing moved), is a move too; a backpack that refuses it (`CanAddChecked` 0x007611A0) leaves it
    ///   where it was, the move not done.
    ///
    /// After a move done (0x006B7797): ammunition (bitm_base `Type` 7) with a main hand in the set whose `Ammo` is not 0 has
    /// ammunition made (`MakeAmmunition` 0x006A0750, 0x006B7813); then, for a member of the active party, the tutorial
    /// control's `SendEvent(0x42E, slot)` (0x006B782C..0x006B788D). Done or not, the stats' `UpdateQuickbarUsable`
    /// (0x0071D4A0). Whether the move was done.
    pub(crate) fn unequip(&mut self, creature: u32, item: u32) -> bool {
        if self
            .game
            .world
            .get(creature)
            .is_none_or(|o| o.kind != ObjectType::Creature)
            || crate::game::items::inventory::item(self.game.world, item).is_none()
        {
            return false;
        }
        self.with_flags(NO_EVENTS | NO_NEW_MARK, |f| {
            let owner = crate::game::items::inventory::item(f.game.world, item).map_or(OBJECT_INVALID, |i| i.owner);
            let slot = f
                .game
                .world
                .get(owner)
                .and_then(|o| o.equipped.iter().find(|(_, i)| **i == item).map(|(s, _)| *s))
                .or_else(|| {
                    f.game
                        .world
                        .get(owner)
                        .and_then(|o| o.weapon_sets.iter().find(|(_, i)| **i == item).map(|((_, s), _)| *s))
                })
                .unwrap_or(SLOT_INVALID);
            let set = f.set_of(owner, item).unwrap_or(-1);
            if f.is_made(item) {
                // 0x006B773D not taken: the destroy, the move marked done, and on to the quickbar alone.
                f.destroy_made_ammo(creature, resolve_set(f.game.world, creature, set));
                crate::gui::quickbar::update_quickbar_usable(f, creature);
                return true;
            }
            // From wherever it is, worn or not (0x006B776B).
            let done = f.move_into(item, creature);
            if done {
                if f.base_column(item, "Type") == Some(TYPE_AMMO) {
                    let set = resolve_set(f.game.world, creature, set);
                    if let Some(launcher) = in_slot(f.game.world, creature, SLOT_MAIN, set) {
                        let want = f.base_column(launcher, "Ammo").unwrap_or(0);
                        if want != 0 {
                            f.make_ammunition(want, launcher, creature, set);
                        }
                    }
                }
                if crate::game::party::membership::in_party(f.game.world, creature) {
                    f.send_training_event(TRAINING_UNEQUIP, Some(u64::from(slot as u8)));
                }
            }
            crate::gui::quickbar::update_quickbar_usable(f, creature);
            done
        })
    }

    /// An item the move into a slot puts out (`ItemLocation::MoveItemTo`'s displaced list, 0x006BCA5D): out of its slot into its wearer's backpack, its stats off and UNEQUIP at once; made
    /// ammunition is destroyed. Not `CCCreature::Unequip`: no ammunition made, no tutorial event.
    fn displace(&mut self, item: u32) {
        if self.is_made(item) {
            self.remove_and_destroy(item);
            return;
        }
        let (owner, slot, set) = self.detach(item);
        self.put_in(owner, item);
        self.equipment_on_item_removed(owner, item, slot, set);
    }

    /// Switches a creature's weapon set (`Equipment::SwitchToSet` `0x007977D0`, DAOLib dev/ITEMS.md, "Read for
    /// DAOParagonEngine #169 (items)"). Phase 1: each slot of the old set, the active set still, is taken out of its
    /// slot into the set's own storage, so the Equipment remove callback runs the on-unequip for each item: its stats
    /// off and an UNEQUIP event. Phase 2: each item stored in the new set is equipped (`CCCreature::Equip`
    /// `0x006BC7F0`, `0x007979C5`-`0x007979E4`) with the set the storage's iterator gives, which is -1
    /// (`SlotItemIteratorImpl` `0x007F4E70` writes the key `{0, 0, slot, -1, -1, -1}`), so the Equipment add callback
    /// (`0x00797D10`) takes it for the active set, still the old one, and runs the on-equip (`0x006C16E0`): stats on,
    /// the weapon style (`0x006B8D40`) and EQUIP. Only then is the active-set attribute set (`0x00797A6B`), so an EQUIP
    /// handler still reads the old set as active.
    pub(crate) fn switch_weapon_set(&mut self, creature: u32, next: i32) {
        // The switch sets the global flags 0x202: no inventory events, and no ammunition made (0x006A0780).
        self.with_flags(NO_EVENTS | NO_AMMO, |f| f.switch_sets(creature, next));
    }

    fn switch_sets(&mut self, creature: u32, next: i32) {
        let now = active_set(self.game.world, creature);
        // A set not below `GetSetCount` (0x0079780C) or the active one (the compare at 0x0079781B) is no switch.
        if !(0..WEAPON_SET_COUNT).contains(&next) || now == next || self.game.world.get(creature).is_none() {
            return;
        }
        for slot in WEAPON_SLOTS {
            let Some(item) = self.game.world.get_mut(creature).and_then(|o| o.equipped.remove(&slot)) else {
                continue;
            };
            self.remove_stats(creature, item);
            if let Some(o) = self.game.world.get_mut(creature) {
                o.weapon_sets.insert((now, slot), item);
            }
            self.equip_event(EVENT_UNEQUIP, creature, item, slot);
        }
        for slot in WEAPON_SLOTS {
            let Some(item) = self
                .game
                .world
                .get(creature)
                .and_then(|o| o.weapon_sets.get(&(next, slot)).copied())
            else {
                continue;
            };
            // `CCCreature::Equip` (CALL 0x007979E4) with the set -1 the storage's iterator gives (0x007F4E70). Where it answers 0 (the
            // creature cannot use the item in the slot) the item goes to the creature's backpack under the flags |= 0x10
            // (`MoveItemToSlot` 0x00762C40, CALL 0x00797A1F after the flags' OR at 0x007979EB, put back after).
            let equipped = self.equip(creature, item, slot, -1); // CALL 0x007979E4
            if !equipped {
                self.with_flags(NO_CAN_ADD, |f| f.move_into(item, creature)); // CALL 0x00797A1F
            }
        }
        if let Some(o) = self.game.world.get_mut(creature) {
            o.state.insert(crate::world::state::object::WEAPON_SET, next);
        }
        self.reapply_passives_for_weapons(creature);
    }

    /// `GetItemInEquipSlot`: for the main hand a natural weapon (BITE) first; the engine's made ammunition (item
    /// +0x5D0) is none (DAOLib dev/script_commands/inventory.md).
    pub(crate) fn item_in_equip_slot(&self, creature: u32, slot: i32, set: i32) -> u32 {
        let bite = (slot == SLOT_MAIN)
            .then(|| {
                self.game
                    .world
                    .get(creature)
                    .and_then(|o| o.equipped.get(&SLOT_BITE).copied())
            })
            .flatten();
        bite.or_else(|| in_slot(self.game.world, creature, slot, set))
            .filter(|i| self.game.world.get(*i).is_some() && !self.is_made(*i))
            .unwrap_or(OBJECT_INVALID)
    }
}

/// The effect row attached to a weapon's projectile (+0x4AC): the ammunition item's local `ITEM_CRUST` (well-known
/// variable 10), 0 for none.
pub(crate) fn weapon_projectile_crust(world: &World, creature: u32) -> i32 {
    in_slot(world, creature, SLOT_RANGEDAMMO, active_set(world, creature))
        .and_then(|ammo| world.get(ammo))
        .and_then(|o| o.locals.ints.get("ITEM_CRUST").copied())
        .unwrap_or(0)
}

/// The base item of the ammunition in `creature`'s ranged slot of its active set (the slot 2 item's +0x464, which
/// `CCCreature::OnAnimEventProjectileLoad` 0x006B6F60 stores in its projectile's +0x4B0 at 0x006B709A); 0 with none, the
/// constructor's.
pub(crate) fn ammunition_base_item(world: &World, creature: u32) -> i32 {
    in_slot(world, creature, SLOT_RANGEDAMMO, active_set(world, creature))
        .and_then(|ammo| crate::game::items::inventory::item(world, ammo))
        .map_or(0, |i| i.base_item)
}

/// How far along its hold node's z an attack's projectile is held (+0x4F0, read by `CProjectile::AttachToHoldNode`
/// 0x007E6F70 at 0x007E7006): bitm_base's `ProjectileOffset` (column 0xFA66B18D, DAOLib dev/gda_schema.csv) of the base
/// item of the main hand's item of the active set (`CRules::GetFloat` on table 6, the column pushed at 0x006B6FE4, in
/// `CCCreature::OnAnimEventProjectileLoad` 0x006B6F60); 0 with no item there or no such cell, the 0.0 the local is
/// given first (0x006B6F99).
pub(crate) fn weapon_projectile_offset(world: &World, tables: Option<&dyn Data>, creature: u32) -> f32 {
    in_slot(world, creature, SLOT_MAIN, active_set(world, creature))
        .and_then(|main| crate::game::items::inventory::item(world, main))
        .and_then(|main| tables?.m2da_float(crate::game::items::BITM_BASE, "ProjectileOffset", main.base_item, ""))
        .unwrap_or(0.0)
}
