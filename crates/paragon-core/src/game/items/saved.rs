//! An item as a save keeps it (issue #20), and an item restored from a save.

use super::{ItemData, ItemProps, WEAPON_SLOTS, active_set, resolve_set};
use crate::game::Game;
use crate::game::crafting;
use crate::game::effects::visuals;
use crate::game::items::equipment;
use crate::game::items::inventory;
use crate::game::items::runes;
use crate::game::items::stacking;
use crate::game::items::worth;
use crate::gui::GameMode;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;
use crate::world::state::script_variables::{Locals, Vars};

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
    /// SavegameItemDamaged is a byte. A missing field leaves the template's damage intact.
    pub damaged: Option<u8>,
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
    /// An older schema missing either list leaves the template properties intact.
    pub has_property_lists: bool,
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

fn merge_vars<T: Clone>(dst: &mut Vars<T>, src: &Vars<T>) {
    for (k, v) in src {
        dst.insert(k.clone(), v.clone());
    }
}

/// An item as a save's load puts it back (the item-list loader `ItemLocation::LoadItemList` 0x007626C0 with the global
/// flags' 0x40, which keeps the newly-acquired mark off, and the item's own `CCItem::LoadFromStruct` 0x00758340): an item
/// that already has the saved id is loaded over (`GetItemById` at the head of 0x007626C0), any other made from its
/// template under that id; then its saved values over what it holds, in its owner's slot or backpack (a stackable pack
/// item can merge into existing stacks). Loading a pack item raises no INVENTORY_ADDED. A fully merged item keeps
/// its id until its queued destroy is delivered. A worn item of the active set raises EQUIP as the Equipment loader's
/// add does (below). The save's properties already include its stats, so they are kept only to be taken off again.
///
/// An item whose template of the exact saved name cannot be read (`CCItem::LoadTemplate` 0x00755820 failing, the
/// cross-campaign lookup of the tables included) is deleted and nothing takes its place (0x007626C0); an empty name
/// makes nothing. A named item so lost in character creation raises the import page's warning (the exe's
/// `SaveLoadProxy::SetFlag_0x170` 0x006CBA90 at 0x00762880, [`World::take_import_item_issues`]).
pub fn restore_item(game: &mut Game<'_>, owner: u32, saved: &SavedItem, holding: Holding) -> Option<u32> {
    let base_resref = saved.resref.to_ascii_lowercase();
    // `CCObject::LoadFromStruct` (0x00698ED0): the saved tag, the saved TemplateResRef where it is empty.
    let tag = if saved.tag.is_empty() {
        base_resref.clone()
    } else {
        saved.tag.clone()
    };
    let (id, script, mut locals) = if saved.id != 0 && game.world.item(saved.id).is_some() {
        game.world.retag(saved.id, &tag);
        let s = game.world.script_state(saved.id)?;
        (saved.id, s.script.clone(), s.locals.clone())
    } else {
        let Some(t) = game.tables.item_template(&base_resref) else {
            game.note(format!("restore: no template for item {}", saved.resref));
            if !saved.resref.is_empty() {
                mark_import_item_issue(game.world);
            }
            return None;
        };
        let id = game.world.add_as(
            (saved.id != 0).then_some(saved.id),
            ObjectType::Item,
            &tag,
            &base_resref,
            OBJECT_INVALID,
            Vec3::ZERO,
        );
        // The item list's load (`ItemLocation::LoadItemList` 0x007626C0) reads the template (`CCItem::LoadTemplate`
        // 0x00755820, its `ReadFields` 0x007572D0) before the save's struct: the name and CCObject's fields are the
        // template's ([`inventory::read_fields`]), as a made item's.
        let d = game.tables;
        d.with_template_fields(&format!("{base_resref}.uti"), &mut |s| {
            inventory::read_fields(game.world, id, s);
        });
        game.world.insert_part(id, ItemData::of(&t))?;
        (id, t.script, t.locals)
    };
    let data = game.world.item_mut(id)?;
    // The stack size is set as read, neither raised to 1 nor clamped (`SetStackSize` with the raw dword of
    // ItemStackSize).
    data.stack = saved.stack;
    data.droppable = saved.droppable;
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
    // GetStructFieldRef (0x00A5A8E0) returns a reference to the list slot even for a null offset.
    // LoadFromStruct (0x007584DA) checks both references, clears the template properties, then adds
    // the saved entries through AddProperty (0x00756800), which refuses a repeated id.
    let (stacking_group, crafting_recipe, infinite) = (
        list_group_of(saved.props.stacking_group),
        saved.props.crafting_recipe,
        saved.props.infinite,
    );
    if saved.has_property_lists {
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
    merge_vars(&mut locals.ints, &saved.locals.ints);
    merge_vars(&mut locals.floats, &saved.locals.floats);
    merge_vars(&mut locals.strings, &saved.locals.strings);
    merge_vars(&mut locals.resources, &saved.locals.resources);
    merge_vars(&mut locals.objects, &saved.locals.objects);
    if let Some(damage) = saved.damaged {
        inventory::set_damaged(game, id, i32::from(damage));
    }
    if let Some(standing) = game.world.standing_mut(id) {
        standing.protection.plot = saved.plot;
    }
    let s = game.world.script_state_mut(id)?;
    s.script = script;
    s.locals = locals;
    let effects = game.world.effects_mut(id)?;
    *effects = saved.effects.clone().into();
    visuals::make_loaded(effects);
    // Improvement over the exe. LoadFromStruct (0x00758340) calls SetMaterialType, which
    // recalculates cost (0x00755430 at 0x007566DC) before loading the runes (0x007588E8).
    // Price the item once with its runes in place so a reload preserves their sale value.
    runes::fit_runes(game, id);
    runes::restore_runes(game, id, &saved.subitems);
    if saved.material.is_some() {
        worth::recalculate_cost(game.world, game.tables, id);
    }
    match holding {
        // The load's flag 0x40 allows stacking. On a complete merge, `ItemLocation::Add` calls
        // `ForScript_DestroyObject(0)` at 0x00762354 or 0x007624B0, just as it does for an ordinary transfer.
        Holding::Pack => {
            if stacking::merge_onto_stacks(game.world, game.tables, owner, id) {
                inventory::for_script_destroy_object(game, id, 0);
            } else {
                inventory::put_in(game, owner, id);
            }
        }
        Holding::Slot { slot, set } => {
            let set = resolve_set(game.world, owner, set);
            let in_active = set == active_set(game.world, owner) || !WEAPON_SLOTS.contains(&slot);
            let Some(c) = game.world.holdings_mut(owner) else {
                return Some(id);
            };
            if in_active {
                c.equipped.insert(slot, id);
            } else {
                c.weapon_sets.insert((set, slot), id);
            }
            if !inventory::place_at_owner(game.world, id, owner) {
                return Some(id);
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
            if in_active {
                equipment::equip_event(game, super::EVENT_EQUIP, owner, id, slot);
            }
        }
    }
    Some(id)
}

/// The import page's item warning, raised and not yet shown: an item list's load lost a named item in character
/// creation ([`mark_import_item_issue`]). The warning itself is the save and load proxy's ImportItemIssues (+0x170,
/// [`crate::gui::views::SaveView::set_flag_0x170`]), which the interface holds outside the rules' world, so the load
/// leaves this for the import's host to take ([`World::take_import_item_issues`]).
#[derive(bevy_ecs::resource::Resource)]
struct ImportItemIssue;

/// What the item list's load does once a named item's template has failed to load and the item made for it is deleted
/// (`ItemLocation::LoadItemList` 0x007626C0, the delete at 0x0076285E). In character creation
/// (`CClientExoApp::GetGameMode` 0x005D5E70 at 0x00762868 answering 11, the `CMP EAX, 0xb` at 0x0076286D) the proxy's
/// ImportItemIssues is raised (`SaveLoadProxy::SetFlag_0x170` 0x006CBA90 with 1 at 0x00762880); in any other mode
/// nothing. An empty name never comes here: no item is made for it (the `size() > 0` before the `new`, which
/// [`restore_item`] tests).
fn mark_import_item_issue(world: &mut World) {
    if world.game_mode_controller().mode() == GameMode::CharGen {
        world.ecs_mut().insert_resource(ImportItemIssue);
    }
}

impl World {
    /// Whether an item list's load has lost a named item in character creation since this was last asked (the
    /// template of its saved name failed to load, [`restore_item`]): asked once, it answers false until the next such
    /// loss. An import's host asks after the import and raises the page's warning
    /// ([`crate::gui::views::SaveView::set_flag_0x170`]).
    pub fn take_import_item_issues(&mut self) -> bool {
        self.ecs_mut().remove_resource::<ImportItemIssue>().is_some()
    }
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
    /// The backpack's list (the location at Inventory +0x8), none where the save has not the list.
    pub backpack: Option<&'a [SavedItem]>,
    /// The plot items' list (the location at Inventory +0x18), none where the save has not the list.
    pub plot_items: Option<&'a [SavedItem]>,
}

/// `Inventory::Load` (0x00740790): the party's inventory from its save. The backpack's list, then the plot items' (each
/// location's load through slot 0x70, 0x007407CC and 0x007407DE: a present list replaces the location's items with
/// its own, in its order, in the party's pack), then the purse (slot 0x1C, 0x007407F0), then the recipes: where the save has the list (`HasField` 0x3F63 at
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
    for (list, items) in [
        (inventory::InventoryList::Backpack, saved.backpack),
        (inventory::InventoryList::PlotItems, saved.plot_items),
    ] {
        // A list the save has empties its location first (`DestroyAllItems` 0x00761720 at 0x0076272D: each item
        // removed and deleted); an absent one leaves it as it is (0x007626C0).
        let Some(items) = items else { continue };
        for old in game.world.inventory_list(party, list).collect::<Vec<_>>() {
            inventory::take_item(game, old); // `Remove(item, -1)`
            game.world.destroy(old); // its `delete`, at once
        }
        for item in items {
            restore_item(game, party, item, Holding::Pack);
        }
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

#[cfg(test)]
mod import_item_issue_tests {
    use super::{Holding, SavedItem, restore_item};
    use crate::game::Game;
    use crate::game_modes::game_mode_controller::NoHost;
    use crate::gui::GameMode;
    use crate::world::World;

    /// Fixture: a saved item of a template no table holds (`Game::bare`'s tables hold none).
    fn lost(resref: &str) -> SavedItem {
        SavedItem {
            resref: resref.into(),
            stack: 1,
            ..SavedItem::default()
        }
    }

    /// A world in `mode` whose hero has had `saved` put back into its pack, and whether an item was made.
    fn restored_in(mode: GameMode, saved: &SavedItem) -> (World, bool) {
        let mut world = World::default();
        world.set_game_mode(mode, false);
        world.update_game_mode(&mut NoHost);
        assert_eq!(world.game_mode_controller().mode(), mode, "fixture: the mode entered");
        let hero = world.hero();
        let made = restore_item(&mut Game::bare(&mut world), hero, saved, Holding::Pack).is_some();
        (world, made)
    }

    /// When a named item's template fails to load in character creation, the item list's load shall raise the import
    /// page's item warning, which is taken once. [`ItemLocation::LoadItemList` 0x007626C0: the delete at 0x0076285E,
    /// `GetGameMode` answering 11 at 0x0076286D, `SaveLoadProxy::SetFlag_0x170` with 1 at 0x00762880]
    #[test]
    fn a_named_item_lost_in_character_creation_raises_the_import_warning_once() {
        let (mut world, made) = restored_in(GameMode::CharGen, &lost("gone_item"));
        assert!(!made, "no item takes the lost one's place");
        assert!(world.take_import_item_issues());
        assert!(!world.take_import_item_issues(), "taken: not raised again");
    }

    /// When a named item's template fails to load in any other mode, the load shall raise no warning. [the `JNZ` at
    /// 0x00762870 past `SetFlag_0x170`]
    #[test]
    fn a_named_item_lost_outside_character_creation_raises_no_warning() {
        let (mut world, made) = restored_in(GameMode::Explore, &lost("gone_item"));
        assert!(!made);
        assert!(!world.take_import_item_issues());
    }

    /// An entry with no template name makes no item and loads no template, so the load shall raise no warning even in
    /// character creation. [0x007626C0: `name.size() > 0` before the item is made]
    #[test]
    fn an_entry_with_no_template_name_raises_no_warning() {
        let (mut world, made) = restored_in(GameMode::CharGen, &lost(""));
        assert!(!made);
        assert!(!world.take_import_item_issues());
    }
}
