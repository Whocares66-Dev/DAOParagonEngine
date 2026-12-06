//! An item as a save keeps it (issue #20), and an item restored from a save.

use super::{ItemData, ItemProps, ItemTemplate, WEAPON_SLOTS, active_set};
use crate::game::Game;
use crate::game::crafting;
use crate::game::effects::visuals;
use crate::game::items::equipment;
use crate::game::items::inventory;
use crate::game::items::runes;
use crate::game::items::stacking;
use crate::game::items::worth;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::state::script_variables::Locals;

/// `SlotItemLocation::PositionToLocation` (0x00797420): an equipment item's saved `Position` as its slot and weapon
/// set. Each float is converted with the x87 rounding mode set to toward zero (`FNSTCW`, `OR 0xC00` at 0x00797432, then
/// `FISTP` for x and, at 0x00797465 and 0x00797472, for y), so it is truncated: slot 2.7 is slot 2.
pub fn position_to_location(position: Vec2) -> (i32, i32) {
    (position.x.trunc() as i32, position.y.trunc() as i32)
}

/// What a save keeps of an item (issue #20), over the template's.
#[derive(Clone, Debug, Default)]
pub struct SavedItem {
    /// The id the save gave it, 0 for any.
    pub id: u32,
    pub resref: String,
    pub tag: String,
    pub stack: i32,
    pub droppable: bool,
    pub damaged: bool,
    pub irremovable: bool,
    pub indestructible: bool,
    pub stealable: bool,
    pub plot: bool,
    /// SavegameItemMaterialType: none where the save has not the field, which leaves the template's material and the
    /// saved cost as they are (`HasField` before the set at 0x00758778 of `CCItem::LoadFromStruct` 0x00758340). The
    /// save's schema declares the field for every item (`CCItem::SaveSchema`), so every item the game's own writer
    /// saved has it.
    pub material: Option<i32>,
    pub ability: i32,
    pub value: i32,
    /// The template's Cost as saved (`BaseCost`, field 0x3FD): none where the save has not the field.
    pub base_cost: Option<i32>,
    pub locals: Locals,
    pub props: ItemProps,
    /// The runes' templates in their slots, empty for an empty slot (`ItemSubitemsResRefs`, 1019).
    pub subitems: Vec<String>,
    /// The item's effect record as saved (SavegameEffectList, #318), put back unapplied.
    pub effects: Vec<crate::game::effects::EffectData>,
    /// The visual effect each property put on its holder (`ItemPropertyVFXID`, 1018), parallel to the properties.
    pub property_vfx: Vec<i32>,
    /// The on-hit property whose visual is shown and its power (16233, 16234; item +0x6D8, +0x6DC): none where the save
    /// lacks them, which leaves the template's.
    pub current_vfx: Option<i32>,
    pub current_vfx_power: Option<i32>,
    /// The heraldry byte (16237 = 0x3F6D, item +0x46C): read where the save has it (0x00758340), written where the
    /// template has the field (0x00754020 at 0x007545A4); none where the save lacks it, the template's staying.
    pub heraldry: Option<i32>,
}

/// Where a restored item is.
#[derive(Clone, Copy, Debug)]
pub enum Holding {
    /// In the owner's backpack (the party's for a member of the pool).
    Pack,
    /// Equipped in a slot of a weapon set.
    Slot { slot: i32, set: i32 },
}

/// The stacking group a container's list reads from a saved Position's y (`ListItemLocation::PositionToLocation`
/// 0x007CA6C0: `FISTP qword` under a truncating control word at 0x007CA704, the low dword stored as the key's group at
/// 0x007CA70A): the float cut toward zero as a 64-bit integer, its low 32 bits an unsigned group
/// (`CCItem::StackingGroupID` is an `Attribute<unsigned int>`, +0x600), so a fraction never makes a group of its own.
fn list_group_of(position_y: f32) -> f32 {
    (position_y as i64) as u32 as f32
}

/// An item as a save's load puts it back (the item-list loader `ItemLocation::LoadItemList` 0x007626C0 with the global
/// flags' 0x40, which keeps the newly-acquired mark off, and the item's own `CCItem::LoadFromStruct` 0x00758340): under
/// its saved id, with its saved values over its template's, in its owner's slot or backpack (a stackable pack item
/// merged onto a stack of the list that takes it whole). Left: the loader's reuse of an item that already has the saved
/// id (`GetItemById` at the head of 0x007626C0, the struct then loaded over it): a load's world holds no item before
/// its lists are read, and `World::add_as` gives such an item another id. A pack item raises no event; a worn item of
/// the active set raises EQUIP as the Equipment loader's add does (below). An equipped item's stats are not added to
/// its wearer's modifiers: the save's properties already hold them; they are only kept to be taken off again.
pub fn restore_item(game: &mut Game<'_>, owner: u32, saved: &SavedItem, holding: Holding) -> Option<u32> {
    let mut resref = saved.resref.to_ascii_lowercase();
    // The game makes some items from a base template and a material, naming them for both
    // (gen_im_arm_cht_mas_wms: the massive chest piece in the material wms): no .uti of that name, the
    // base's is the template, the saved material the rest.
    let template = loop {
        if let Some(t) = game.tables().item_template(&resref) {
            break Some(t);
        }
        match resref.rfind('_') {
            Some(at) if at > 0 => resref.truncate(at),
            _ => break None,
        }
    };
    // An item whose template cannot be read (an add-in's, enciphered) is kept all the same, as the save has it: the
    // object, its slot or place in the backpack, its stack and flags; only what the template adds is missing.
    let no_template = template.is_none();
    let t = template.unwrap_or_else(|| {
        game.note(format!("restore: no template for item {}", saved.resref));
        resref = saved.resref.to_ascii_lowercase();
        ItemTemplate {
            stack: saved.stack,
            cost: saved.value,
            ..ItemTemplate::default()
        }
    });
    let tag = if !saved.tag.is_empty() {
        saved.tag.clone()
    } else if t.tag.is_empty() {
        resref.clone()
    } else {
        t.tag.clone()
    };
    let id = game.world.add_as(
        (saved.id != 0).then_some(saved.id),
        ObjectType::Item,
        &tag,
        &saved.resref.to_ascii_lowercase(),
        OBJECT_INVALID,
        Vec3::ZERO,
    );
    // The item list's load (`ItemLocation::LoadItemList` 0x007626C0) reads the template (`CCItem::LoadTemplate`
    // 0x00755820, its `ReadFields` 0x007572D0) before the save's struct: the name and CCObject's fields are the
    // template's ([`inventory::read_fields`]), as a made item's.
    if !no_template {
        let d = game.tables();
        d.with_template_fields(&format!("{resref}.uti"), &mut |s| {
            inventory::read_fields(game.world, id, s);
        });
    }
    let mut data = ItemData::of(&t);
    data.no_template = no_template;
    // The stack size is set as read, neither raised to 1 nor clamped (`SetStackSize` with the raw dword of
    // ItemStackSize).
    data.stack = saved.stack;
    data.droppable = saved.droppable;
    data.damaged = saved.damaged;
    data.irremovable = saved.irremovable;
    data.indestructible = saved.indestructible;
    data.stealable = saved.stealable;
    data.plot = saved.plot;
    // The material is set where the save has the field, the material 0 like any other (`SetMaterialType` 0x00756540,
    // called at 0x00758778 with the field's dword).
    if let Some(material) = saved.material {
        data.material = material;
    }
    // ItemAbilityID (0x3F3) goes through SetItemAbilityId as it is, 0 and a negative one too (0x00758489-0x00758491):
    // the writer 0x00754020 writes the field for every item (0x007540FA), so every save has it.
    data.ability = saved.ability;
    data.value = saved.value;
    // The loader reads BaseCost over the template's only where the save has the field (`CCItem::LoadFromStruct`
    // 0x00758340, the read at 0x007586B0), even when its value is 0.
    if let Some(cost) = saved.base_cost {
        data.base_cost = cost;
    }
    // The loader (`CCItem::LoadFromStruct` 0x00758340) reads the four property lists only when the property and power
    // lists are there (an item with none writes them empty, which read as absent): it then clears the item's lists and
    // adds each entry through `AddProperty` (0x00756800), which refuses an id the item has; with them absent the
    // template's stand.
    let (stacking_group, crafting_recipe, infinite) = (
        list_group_of(saved.props.stacking_group),
        saved.props.crafting_recipe,
        saved.props.infinite,
    );
    if !saved.props.properties.is_empty() && !saved.props.powers.is_empty() {
        data.props.properties.clear();
        data.props.powers.clear();
        data.props.property_effects.clear();
        data.property_vfx.effects.clear();
        for (at, &id) in saved.props.properties.iter().enumerate() {
            if data.props.properties.contains(&id) {
                continue;
            }
            data.props.properties.push(id);
            data.props.powers.push(saved.props.powers.get(at).copied().unwrap_or(0));
            data.props
                .property_effects
                .push(saved.props.property_effects.get(at).copied().unwrap_or(-1));
            data.property_vfx
                .effects
                .push(saved.property_vfx.get(at).copied().unwrap_or(-1));
        }
    }
    data.props.stacking_group = stacking_group;
    data.props.crafting_recipe = crafting_recipe;
    data.props.infinite = infinite;
    // 16237 (+0x46C), read only where present and set (0x00758340: `HasField`, not unset, `GetUInt8`).
    if let Some(heraldry) = saved.heraldry {
        data.heraldry = i32::from(heraldry as u8); // GetUInt8: one byte
    }
    // 16233 and 16234, read only where present and set (0x00758340).
    if let Some(current) = saved.current_vfx {
        data.property_vfx.current = current;
    }
    if let Some(power) = saved.current_vfx_power {
        data.property_vfx.power = power;
    }
    // The Position's y is a stacking group only in a container's list; in equipment it is the weapon set.
    if !matches!(holding, Holding::Pack) {
        data.props.stacking_group = 0.0;
    }
    let mut locals = t.locals;
    for (k, v) in &saved.locals.ints {
        locals.ints.insert(k.clone(), *v);
    }
    for (k, v) in &saved.locals.floats {
        locals.floats.insert(k.clone(), *v);
    }
    for (k, v) in &saved.locals.strings {
        locals.strings.insert(k.clone(), v.clone());
    }
    for (k, v) in &saved.locals.resources {
        locals.resources.insert(k.clone(), v.clone());
    }
    for (k, v) in &saved.locals.objects {
        locals.objects.insert(k.clone(), *v);
    }
    game.world.insert_part(id, data)?;
    let s = game.world.script_state_mut(id)?;
    s.script = t.script;
    s.locals = locals;
    let effects = game.world.effects_mut(id)?;
    *effects = saved.effects.clone().into();
    visuals::make_loaded(effects);
    // The save's MaterialType goes through SetItemMaterialType (0x00758340), which sizes the slots, then its runes.
    runes::fit_runes(game, id);
    // `SetMaterialType` ends by counting the Cost again (`RecalculateCost` 0x00755430, called at 0x007566DC), after the
    // loader has read the saved ItemCost and before it makes the runes (`CreateItemFromTemplate` at 0x007588E8): the
    // saved cost is counted over from the base cost, the material and the properties, with no rune yet in a slot, so an
    // item saved with runes is put back without their worth. A save without the material field keeps the saved cost. An
    // item whose template cannot be read and whose save holds no BaseCost has no base cost to count from: its saved
    // cost is all that is known of it, and is kept.
    let countable = !no_template || saved.base_cost.is_some();
    if saved.material.is_some() && countable {
        worth::recalculate_cost(game.world, game.tables(), id);
    }
    runes::restore_runes(game, id, &saved.subitems);
    match holding {
        // The list's add (`ItemLocation::Add` 0x00762240) runs under the load's flag 0x40, which is not the no-merge
        // bit (0x1): with nothing at the item's own place it offers the item to each stack of the list in turn, and one
        // that takes it whole uses the loaded item up (`MergeStack` 0x00755D10, then the item's destroy), as a
        // template's list does (`inventory::add_listed`).
        Holding::Pack => {
            if stacking::merge_onto_stacks(game.world, game.tables(), owner, id) {
                game.world.destroy(id);
            } else {
                inventory::put_in(game, owner, id);
            }
        }
        Holding::Slot { slot, set } => {
            let active = active_set(game.world, owner);
            let Some(c) = game.world.holdings_mut(owner) else {
                return Some(id);
            };
            if set == active || !WEAPON_SLOTS.contains(&slot) {
                c.equipped.insert(slot, id);
            } else {
                c.weapon_sets.insert((set, slot), id);
            }
            let Some(&crate::world::state::object::place::Place { area, position, .. }) = game.world.place(owner)
            else {
                return Some(id);
            };
            if let Some(o) = game.world.place_mut(id) {
                o.area = area;
                o.position = position;
            }
            if let Some(i) = game.world.item_mut(id) {
                i.owner = owner;
            }
            // The style is not saved (the creature's writer 0x006B2470 writes none of the combat data, its restore
            // 0x006BE980 calls neither 0x006B8D40 nor 0x006BDC70; DAOLib dev/ITEMS.md, "When it is recomputed",
            // a9c9692): the Equipment loader (0x00797F70, vtable slot 27) sets the active set, then adds the items
            // (0x007626C0), and each active-set item's add callback runs the on-equip, whose recompute (0x006C1808) is
            // the style's. So it is worked out here as the on-equip of each item of the active set, after it is placed,
            // not for a stowed set's. The loader adds each item through the location's slot +4 (ItemLocation's add
            // 0x00762240), whose every success joins at 0x00762558: item +0x4E8 set, then slot +0x54. The same on-equip
            // works the weapon condition out again and moves the conditional passives with it (`0x0071B970` at
            // `0x006C18A8`, outside the creature +0xC58 test that keeps a restored creature's items' stats off:
            // `crate::game::abilities::passives::properties_loaded`; #303). The on-equip's replay of the item's record
            // (holder slot 5, 0x006C1859) outside the weapons' slots, and a hand item's stealth and ghost treatments
            // (0x006C1881, 0x006C1893), run on a load's equip too: 0x006C16E0's +0xC58 test keeps only the stats
            // (0x0071B3C0, 0x00759A40) off a restored creature, they are after it, before 0x0071B970 (#318); the
            // creature's stealth and ghost are read before its equipment (0x006BED06, 0x006BED8A, the equipment at
            // 0x006BEF69 of 0x006BE980). `equip_event` does them. The on-equip ends in EQUIP (event 0xB) delivered at
            // once, with the slot and the equip-by-player bit (0x80 of 0x00C371B4: a load has 0x40 and not it), unless
            // the item is made ammunition (0x006C16E0: IsEventEnabled(0xB), then +0x5D0). The Equipment's add callback
            // calls the on-equip for an item the add did not merge into a stack (ItemMove +0x30, 0x00762240; a fresh
            // load never merges). It is the event player_core's `ItemSet_Update` answers (and the enchantment's), which
            // puts a worn set's "Item Set Bonus" (ability 200253) on a creature whose save lists no effect for it: a
            // party-pool member's list is never saved (#422).
            if set == active || !WEAPON_SLOTS.contains(&slot) {
                equipment::equip_event(game, super::EVENT_EQUIP, owner, id, slot);
            }
        }
    }
    Some(id)
}

/// What a save keeps of the party's `Inventory` (the struct `Inventory::Load` 0x00740790 reads).
#[derive(Clone, Copy, Debug, Default)]
pub struct SavedInventory<'a> {
    /// The purse (Money 16212, `Money::Load` 0x007CA0C0).
    pub money: i32,
    /// MaxItems, none where the record lacks it.
    pub max_items: Option<i32>,
    /// SavegameCraftingRecipeList (0x3F63, 16227), none where the save has not the field.
    pub recipes: Option<&'a [i32]>,
    /// The backpack's list (the location at Inventory +0x8).
    pub backpack: &'a [SavedItem],
    /// The plot items' list (the location at Inventory +0x18).
    pub plot_items: &'a [SavedItem],
}

/// `Inventory::Load` (0x00740790): the party's inventory from its save. The backpack's list, then the plot items' (each
/// location's load through slot 0x70, 0x007407CC and 0x007407DE: every item, in its list's order, into the party's
/// pack), then the purse (slot 0x1C, 0x007407F0), then the recipes: where the save has the list (`HasField` 0x3F63 at
/// 0x007407F9) the known ones are cleared (0x0074082C) and each saved id appended unless it is there already (`IndexOf`
/// 0x0074086D, `push_back` 0x0074087E only on -1); without it they are left as they are.
///
/// The backpack's load (`Backpack::Load` 0x0080D160 -> `ListItemLocation::LoadItemList` 0x007CA990) reads MaxItems into
/// the location's limit before its list, whatever it reads, 0 and below included (0x007CA9C6). The purse is written by
/// the attribute's own setter (`Money::Load` 0x007CA0C0, slot 0x54 at 0x007CA0FA), not `Money::Add`: its change byte is
/// not set.
///
/// Not ported: the reference's null test after `GetStructFieldRef` (0x00740817), which `HasField` has already answered;
/// the list's address (0x00740821) and each id's attribute wrapper (0x00740859, 0x0074088F), the exe's own plumbing.
pub fn inventory_load(game: &mut Game<'_>, party: u32, saved: &SavedInventory<'_>) {
    if let Some(slots) = saved.max_items {
        game.world.set_max_slots(party, slots);
    }
    for item in saved.backpack.iter().chain(saved.plot_items) {
        restore_item(game, party, item, Holding::Pack);
    }
    if let Some(p) = game.world.holdings_mut(party) {
        p.purse.money = saved.money;
    }
    if let Some(recipes) = saved.recipes {
        if let Some(p) = game.world.holdings_mut(party) {
            p.recipes.clear();
        }
        for &recipe in recipes {
            crafting::learn_recipe(game.world, party, recipe);
        }
    }
}

/// ItemSubitemsResRefs from an item's rune slots (the writer 0x00754020): none where every slot is empty, else each
/// slot's rune's template, empty for an empty slot or a rune gone.
pub fn saved_subitems(world: &World, runes: &[u32]) -> Vec<String> {
    if runes.iter().all(|r| *r == OBJECT_INVALID) {
        Vec::new()
    } else {
        runes
            .iter()
            .map(|r| world.get(*r).map_or(String::new(), |o| o.resref.clone()))
            .collect()
    }
}

/// ItemPropertyVFXID (1018) as the writer 0x00754020 writes it for every item: one id per property, -1 for a property
/// that put no visual on.
pub fn saved_property_vfx(effects: &[i32], properties: usize) -> Vec<i32> {
    let mut ids = effects.to_vec();
    ids.resize(properties, -1);
    ids
}

/// A saved tag is "" where it equals the template's resref (the loader maps "" back to it): `CCObject::SaveToStruct`
/// (0x00697EE0) compares the tag (+0xB8) with the resref (+0x1CC) by `std::operator==` (0x004C0DE0 at 0x00698197, an
/// exact `wstring::compare`), so a tag differing from the resref only in case is written as it is.
pub fn tag_of(tag: &str, template: &str) -> String {
    if tag == template { String::new() } else { tag.to_owned() }
}
