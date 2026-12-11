//! A dead creature's body bag: whether it has loot, and the bag spawned for it.

use crate::game::Game;
use crate::game::combat::decay;
use crate::game::effects::shimmer;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::objects::placeables;
use crate::world::state::object::ObjectType;

/// The template of the placeable a body bag is (the exe's `gen_ip_bodybag`, which `CCCreature::ForScript_SpawnBodyBag`
/// names).
pub(super) const BODY_BAG: &str = "gen_ip_bodybag";

/// The body bag a creature records (+0x790) as it stands: what SpawnBodyBag or a save wrote, else the constructor's
/// OBJECT_INVALID (`OR EDI, -1` at 0x006BA1DB, stored at 0x006BA3B4 by `CCCreature::CCCreature` 0x006B9ED0). Every
/// reader of the link reads it here.
pub(crate) fn recorded_body_bag(c: &crate::game::combat::CreatureData) -> u32 {
    c.corpse.body_bag.unwrap_or(OBJECT_INVALID)
}

/// A creature's body bag, where SpawnBodyBag left one that is still there.
pub(crate) fn body_bag(world: &World, creature: u32) -> u32 {
    world
        .creature(creature)
        .map(recorded_body_bag)
        .filter(|&b| world.get(b).is_some())
        .unwrap_or(OBJECT_INVALID)
}

/// `ScriptCommand::GETCREATUREBODYBAG` (0x0065F3D0): a creature's +0x790 as it stands (read at 0x0065F407), the bag
/// SpawnBodyBag recorded, whether or not that bag is still there; OBJECT_INVALID (-1, `OR ESI,-1` at 0x0065F3DD) for a
/// creature with none recorded, and for anything `GetCreatureById` (0x005D58C0) does not find a creature.
pub(crate) fn get_creature_body_bag(world: &World, creature: u32) -> u32 {
    world
        .creature(creature)
        .filter(|_| crate::game::combat::is_creature(world, creature))
        .map_or(OBJECT_INVALID, recorded_body_bag)
}

/// Whether a creature has anything to loot (`CCCreature::HasLootableItems` `0x006A90D0`, DAOLib dev/COMBAT.md, "Loot"):
/// money first (the count at +0xBF0), then a droppable item (`CCItem::IsDroppableByte` `0x006A4440`, item +0x4B0) in
/// the equipment (+0xBE0), then one in the inventory (+0xBF0).
pub(crate) fn has_loot(world: &World, o: &crate::world::state::object::Object) -> bool {
    let pack = world.pack_of(o.id);
    let holdings = world.holdings(pack);
    let droppable = |&id: &u32| world.item(id).is_some_and(|item| item.droppable);
    if holdings.is_some_and(|h| h.purse.money > 0 || h.inventory.iter().any(droppable)) {
        return true;
    }

    let equipment = if pack == o.id { holdings } else { world.holdings(o.id) };
    equipment.is_some_and(|h| h.equipped.values().chain(h.weapon_sets.values()).any(droppable))
}

/// SpawnBodyBag, as `CCCreature::ForScript_SpawnBodyBag` (`0x006A91E0`, read here): first, whatever follows, a
/// DecayBehaviour 3 creature (Rage Demon, Shade, Ash Wraith) has `SetDecayDelay(1000)` (0x0069F360), bag or none, so
/// one with nothing to loot fades a second on; then, unless forced, only for a creature dead and not (without loot and
/// with no bag yet) nor pooled (+0xB60, `decay::pooled`). Made ammunition is no loot (#320, `default_ammo`). "A bag" is
/// the creature's +0x790 as it stands, not whether that bag is still there: with no bag recorded (-1) the placeable
/// `gen_ip_bodybag` is made, active and with its template's script, in the creature's area (`CCArea::CreateObject`
/// 0x00687830, CALL 0x006A92D3); with one recorded it is that placeable (`GetPlaceableById` 0x005D5B40, CALL
/// 0x006A92E1), left in its area and its activity, and nothing is done when it is gone or no placeable. Either way the
/// bag is moved to the creature's place (`SetPosition` 0x00695540) and given its orientation vector as it is
/// (`SetOrientation` 0x00694CE0 copies +0x130), made interactive (`SetObjectInteractive(1)` 0x0069BA70); the creature
/// keeps its body bag (+0x790) and the bag its creature (+0x664 on the placeable: its container's `lootable_object`).
/// Nothing moves into it here (the bag's slot 0x130 only copies the creature's name): the creature's droppable items,
/// backpack then worn, and its money go into the bag when it is opened or
/// the corpse decays (0x006B9620; decay.rs). Nothing for a creature in no area. The bag is the script world's: drawing
/// it is the host's.
pub(crate) fn spawn_body_bag(game: &mut Game<'_>, creature: u32, force: bool) {
    if !crate::game::combat::is_creature(game.world, creature) {
        return;
    }
    if decay::behaviour(game.world, game.tables, creature) == decay::BEHAVIOUR_SHORT_DELAY {
        decay::set_decay_delay(game.world, creature, 1000.0);
    }
    let world = &mut *game.world;
    let (Some(o), Some(place)) = (world.get(creature), world.place(creature)) else {
        return;
    };
    if world.get(place.area).is_none() {
        return;
    }
    // +0x790 as it stands (0x006A9255, 0x006A92B9): a bag destroyed since is still recorded.
    let recorded = world.creature(creature).map_or(OBJECT_INVALID, recorded_body_bag);
    if !force
        && !(world.creature_dead(creature)
            && !decay::pooled(world, creature)
            && (recorded != OBJECT_INVALID || has_loot(world, o)))
    {
        return;
    }
    // `GetPlaceableById` answering null (0x006A92EA `JZ 0x006A9370`): nothing more.
    if recorded != OBJECT_INVALID && !world.get(recorded).is_some_and(|b| b.kind == ObjectType::Placeable) {
        return;
    }
    let (text, strref) = (o.name.text.clone(), o.name.strref);
    let (area, position, orientation) = (place.area, place.position, place.orientation);
    let bag = if recorded == OBJECT_INVALID {
        // `CCArea::CreateObject(area, 10, gen_ip_bodybag, the creature's place)` (0x00687830, CALL 0x006A92D3): the bag
        // is the template's, its health (1), its use, its plot flag, its appearance, its script and its variables
        // (`placeable_core` reads the PLC_ ones), read as any placeable from its template is (#596: made bare, its
        // health was 0, so `ApproachTargetValid` found it dead and no use of it ever reached the fill). The area's call
        // sets no activity and SpawnBodyBag none after it: the bag is active as a new object is. A null answer (a
        // template that does not load) does nothing more (the `this_01 != 0` test after the call).
        let at = crate::game::commands::Location {
            area,
            position,
            ..crate::game::commands::Location::empty()
        };
        let bag = crate::world::objects::create::create_in_area(
            game,
            area,
            ObjectType::Placeable.bit(),
            BODY_BAG,
            at,
            "",
            true,
        );
        if bag == OBJECT_INVALID {
            return;
        }
        bag
    } else {
        recorded
    };
    // `CCObject::AddInteractiveEffect` on the creature (0x006A92F2), first: its slot 0x94 decides (a dead, interactive
    // creature with something to loot shows the marker).
    shimmer::add_marker(game, creature);
    let world = &mut *game.world;
    if let Some(o) = world.creature_mut(creature) {
        o.corpse.body_bag = Some(bag);
    }
    if let Some(h) = world.placeable_mut(bag) {
        h.container.lootable_object = Some(creature);
    }
    if let Some(b) = world.place_mut(bag) {
        b.position = position;
        b.orientation = orientation;
        // The creature's appearance is not taken here: `CacheBodyBagAppearanceType` (0x0074CB30) takes it at the first
        // ask of the bag's use radius ([`crate::world::doors::cache_body_bag_appearance_type`]).
    }
    // SpawnBodyBag's `CCPlaceable::SetIsBodyBag(1)` (0x006A933C): the bag is not drawn, the corpse is.
    placeables::set_is_body_bag(world, bag, 1);
    // The bag's vtable slot 0x164 with 1 (0x006A9343..0x006A934D): `CCObject::ForScript_SetPlot` (0x00699FD0,
    // CCPlaceable's vftable 0x00B1C084 + 0x164), so the bag is plot (IsPlot; the scripts' plot tests leave it be).
    if let Some(b) = world.standing_mut(bag) {
        b.protection.plot = true;
    }
    // `CCObject::SetObjectInteractive(1)` on the bag (0x0069BA70, CALL at 0x006A9353): the byte, then its marker by its
    // slot 0x94 (an empty bag shows none).
    shimmer::set_object_interactive(game, bag, true);
    // Slot 0x130 (0x0074CFC0) copies the creature's name to the bag, so the loot panel is titled with it and keeps
    // it after the corpse has decayed.
    placeables::for_script_set_loc_name(game.world, bag, text, strref);
}
