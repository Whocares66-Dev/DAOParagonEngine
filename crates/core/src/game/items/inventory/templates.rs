//! Create and copy items, and load the item lists from templates.

use super::{add_item, is_placeable, possessor};
use crate::game::Game;
use crate::game::effects::shimmer;
use crate::game::items::{ItemData, runes, stacking, worth};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The text `CCItem::ReadFields` (0x007572D0) gives the item's name (`LocString::SetText` on the name attribute +0xD4,
/// the literal `<CCItem>`) before it reads anything of the template, which the template's LocName and LocalizedName
/// replace.
pub const UNREAD_ITEM_NAME: &str = "<CCItem>";

/// An item template's name, `LocalizedName`, read by `CCItem::ReadFields` (0x007572D0) after CCObject's part with the
/// name as it stands as the default and set through `ForScript_SetLocName`.
pub const LOCALIZED_NAME: crate::world::state::record::Handle<crate::world::state::object::TlkString> =
    crate::world::state::record::Handle::template("LocalizedName", crate::world::state::record::Width::Tlk);

/// `CCItem::ReadFields` (0x007572D0), its part over the object and the name: the name's text set to
/// [`UNREAD_ITEM_NAME`] (`SetText`, which leaves the strref), CCObject's part (`CCObject::ReadFields` 0x0069AAD0:
/// GroupId, TeamId, Plot, Immortal, IsDestroyable, LocName, InteractRadius), then LocalizedName over the name
/// (`ForScript_SetLocName`). The template's other fields are the host's
/// [`ItemTemplate`](crate::game::items::ItemTemplate), which [`make_item`] lays on.
pub fn read_fields(world: &mut World, id: u32, s: &dyn crate::world::state::record::Source) {
    let Some(o) = world.get_mut(id) else { return };
    o.name.text = Some(UNREAD_ITEM_NAME.to_owned());
    crate::world::state::object::saved::read_fields(world, id, s); // CALL 0x0069AAD0
    if let Some(name) = LOCALIZED_NAME.read_template(s) {
        crate::world::objects::placeables::for_script_set_loc_name(world, id, name.text, name.strref);
    }
}

/// Makes an item from its template, held by no one; none where there is no such template. The template's fields are
/// the item's as `CCItem::ReadFields` (0x007572D0) reads them ([`read_fields`], `ItemData::of`). Left of that load:
/// - where bitm_base is not there or has no row for the base item it stops after Description and InvSubgroup and
///   answers 0 (0x0075744B, 0x00757468); what `CCItem::LoadTemplate` (0x00755820) hands on to its callers, whose code
///   says what becomes of such an item, not the load's. Here the item is made with all its fields;
/// - Droppable, Stealable (0x00757884, 0x007578A3, default 0) and StackSize (0x007574FE, default the item's own): no
///   item template of the install has the fields (DAOLib's `dev/gff3_schema_uti.csv`, the fields of all 1,275), so the
///   defaults are what is read;
/// - Icon, cut at its first '.', into +0x48C (0x00757870), and the int into +0x468 (0x007575C7, its label the
///   string at 0x00B1C864): `ItemTemplate` holds neither: the views read the icon from the template's file
///   (crates/paragon/src/ui/gui.rs), and nothing of core reads +0x468;
/// - the on-hit property's two fields in the install's templates: the load's rule for them is `ItemData::of`'s, but
///   their labels are the strings at 0x00B1C840 and 0x00B1C834, which the load's code does not hold, so the install's
///   reader gives the reads' defaults (`ItemTemplate::on_hit`);
/// - a template with no PropertiesList, which gets no on-hit property either (0x0075768E): every item template of
///   the install has the list.
pub(crate) fn make_item(game: &mut Game<'_>, resref: &str) -> Option<u32> {
    let resref: std::borrow::Cow<'_, str> = if resref.bytes().any(|b| b.is_ascii_uppercase()) {
        std::borrow::Cow::Owned(resref.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(resref)
    };
    let resref = resref.strip_suffix(".uti").unwrap_or(&resref);
    let t = game.tables().item_template(resref)?;
    // `CCItem::LoadTemplate` (0x00755820) is called with no tag by both its callers (`CreateFromTemplate` 0x00757F0F,
    // `MakeAmmunition` 0x006A0855), so the tag is the template's Tag alone: `CCObject::ReadFields` (0x0069AAD0) assigns
    // only a Tag read non-empty, over the empty string the object was made with (`CCObject::CCObject` 0x00699670), so a
    // template with no Tag makes an item with an empty one.
    let id = game
        .world
        .add(ObjectType::Item, &t.tag, resref, OBJECT_INVALID, Vec3::ZERO);
    game.world.insert_part(id, ItemData::of(&t))?;
    let d = game.tables();
    d.with_template_fields(&format!("{resref}.uti"), &mut |s| read_fields(game.world, id, s));
    let s = game.world.script_state_mut(id)?;
    s.script = t.script;
    s.locals = t.locals;
    // The template load sets the material through SetItemMaterialType (0x007572D0 calls 0x00756540 at 0x00757558),
    // which sizes the rune slots.
    runes::fit_runes(game, id);
    // The template load's last step counts the Cost (0x0075795C).
    worth::recalculate_cost(game.world, game.tables(), id);
    Some(id)
}

/// `CreateItemOnObject` (0x00673630): nothing unless `count` is above 0 and the target has an inventory (a creature,
/// placeable or store); the items made ([`items_from_template`]); each tagged if a tag is given and droppable as
/// asked; each added as loot is (`add_item`), INVENTORY_ADDED queued for each placed one (copper onto the party becomes
/// money, no item); then a placeable target made interactive. The last item's id, or none.
pub fn create_items(game: &mut Game<'_>, resref: &str, target: u32, count: i32, tag: &str, droppable: bool) -> u32 {
    if count <= 0 || !possessor(game.world, target) {
        return OBJECT_INVALID;
    }
    let items = items_from_template(game, resref, count);
    // `VectorBackOrDefault` (0x0066DF50, CALL at 0x0067385E): the id is the made list's back, the last item
    // `CreateItemsFromTemplate` pushed (0x007595A0 pushes each in turn), not its first.
    let Some(&last) = items.last() else {
        return OBJECT_INVALID;
    };
    for item in items {
        if let Some(o) = game.world.get_mut(item) {
            // `CCObject::SetTag` (0x00757F65) keeps "player" for the hero alone: an item keeps the tag it had.
            if !tag.is_empty() && tag != "player" {
                o.tag = tag.to_owned();
            }
        }
        if let Some(i) = game.world.item_mut(item) {
            i.droppable = droppable;
        }
        // Its tag given as it is made: registered under it (World::by_tag).
        if !tag.is_empty() {
            game.world.register(item);
        }
        // One by one through the same add as loot (0x007634B0 -> 0x00762D60 -> 0x00762C40 -> `Inventory::Add`
        // 0x00740950; DAOLib dev/ITEMS.md "Copper made by it"): copper onto a pool member goes whole to the
        // party's money, the item deleted and no INVENTORY_ADDED raised; the others are placed (or merged) and
        // INVENTORY_ADDED is queued. The flag 0x10 skips `CanAdd`, so no capacity test.
        add_item(game, item, target);
    }
    // The target's placeable cast (its slot 0x24, `CALL EAX` at 0x0067388C) not null: `SetObjectInteractive(1)`
    // (0x0069BA70, CALL at 0x00673896), so a chest given items is offered for looting.
    if is_placeable(game.world, target) {
        shimmer::set_object_interactive(game, target, true);
    }
    // The id the handler reads after the add (0x0067385E): for copper a freed item's, [I] its old id.
    last
}

/// `CCItem::CreateItemsFromTemplate(list, tag, count)` (0x007595A0): the first item made from the template (none, and
/// nothing, where there is no such template: 0x007595DF). A count of 1 or less (0x00759612) is that one item, its stack
/// the template's. Else an item that stacks (`IsStackable` 0x00753C60: not made ammunition, its bitm_base StackSize
/// above 1; 0x00759621) is split into full stacks of that size, the last holding the rest (0x0075963A); one that does
/// not is `count` items (0x007596C3..0x00759719). Each further item is a copy of the first ([`copy_from`]:
/// `CCItem_copy` and `CopyFrom` at 0x00759698 and 0x00759706), so it has none of the template's script variables.
pub(crate) fn items_from_template(game: &mut Game<'_>, resref: &str, count: i32) -> Vec<u32> {
    let Some(first) = make_item(game, resref) else {
        return Vec::new();
    };
    let mut items = vec![first];
    if count <= 1 {
        return items;
    }
    if stacking::stacks(game.world, game.tables(), first) {
        let most = stacking::max_stack(game.world, game.tables(), first);
        let mut left = count;
        let mut item = first;
        loop {
            if left <= most {
                if let Some(i) = game.world.item_mut(item) {
                    i.stack = left;
                }
                break;
            }
            if let Some(i) = game.world.item_mut(item) {
                i.stack = most;
            }
            left -= most;
            let Some(next) = copy_from(game, first) else { break };
            items.push(next);
            item = next;
        }
    } else {
        for _ in 1..count {
            if let Some(copy) = copy_from(game, first) {
                items.push(copy);
            }
        }
    }
    items
}

/// A new item made a copy of `source`: `CCItem::CCItem_copy` (0x00756DA0, a new object of its own, its script variables
/// empty, its stack and `StackingGroupID` the source's) and then `CCItem::CopyFrom` (0x007589D0) with the source and 0,
/// as both its callers give it (`SplitOff` 0x007597A1 and 0x00759818, `CreateItemsFromTemplate` 0x00759685 and
/// 0x007596F5), so the script variables are not copied (`CMP [ESP+0x3C], 1` at 0x00758A87 skips
/// `ScriptVarTable::CopyFrom`). It takes the source's tag, name, resref, plot flag, event script, effects (only those
/// whose word +0x48, the invalid mark a script's effect-invalidating command sets (0x007A1920), is 0: 0x00758B19),
/// droppable and stealable, base item, stack, material, the item's other attributes (damaged, newly acquired,
/// irremovable, indestructible, infinite, ability, value, base cost, trade state, InvSubgroup) and its property lists.
/// It is held by no one and in no location (+0x4A8 -1 at 0x00758B7F, +0x4E8 0 at 0x00758C28), so the material's setter
/// (0x00756540 at 0x00758C68) touches no wearer and re-adds it nowhere. Its rune slots are its own, sized by that
/// setter for the copy (whose variables are empty), its runes none; each property's kept effect and visual are -1
/// (+0x6B8 and +0x6C8 cleared and refilled for the properties' count, 0x00758EB3..0x00758FA3). The value the setter
/// counts is overwritten by the source's (+0x5A8 at 0x00758DDC). Nothing of the made-ammunition flag (+0x5D0, the
/// constructor's false) or the reservations (+0x6EC, the constructor's empty) is copied. The variation and the heraldry
/// are the source's by the constructor (`CItem::CItem_copy` 0x00A66320), the material progression (+0x50C), unique
/// (+0x610) and the recipe (+0x670) by `CopyFrom`.
///
/// Left: the on-hit property shown and its power (+0x6D8, +0x6DC) are written by neither the constructor nor
/// `CopyFrom`, so the exe's copy holds whatever its memory held; here they are the source's.
pub(crate) fn copy_from(game: &mut Game<'_>, source: u32) -> Option<u32> {
    let o = game.world.get(source)?;
    let mut data = game.world.item(source).cloned()?;
    let (tag, resref, name) = (o.tag.clone(), o.resref.clone(), o.name.clone());
    let plot = game.world.standing(source)?.protection.plot;
    let script = game.world.script_state(source)?.script.clone();
    let effects: Vec<_> = game.world.effects(source)?.valid().cloned().collect();
    data.owner = OBJECT_INVALID;
    data.made = false;
    data.reservations.clear();
    data.runes.clear();
    let properties = data.props.properties.len();
    data.props.property_effects = vec![-1; properties];
    data.property_vfx.effects = vec![-1; properties];
    let id = game
        .world
        .add(ObjectType::Item, &tag, &resref, OBJECT_INVALID, Vec3::ZERO);
    game.world.script_state_mut(id)?.script = script;
    game.world.insert_part(id, data)?;
    game.world.get_mut(id)?.name = name;
    // The plot byte (+0x2C4, copied at 0x00758A8C..0x00758A92); the object's other records are the new item's own.
    game.world.standing_mut(id)?.protection.plot = plot;
    *game.world.effects_mut(id)? = effects.into();
    // `SetItemMaterialType` (0x00758C68): the copy's rune slots sized for it; its cost is the source's after.
    runes::fit_runes(game, id);
    Some(id)
}
