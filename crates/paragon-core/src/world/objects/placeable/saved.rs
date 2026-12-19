//! A placeable's fields read from its template or its area's instance, read from a save's struct, and written into one
//! (`CCPlaceable::ReadFields` 0x00750370, `CCPlaceable::LoadFromStruct` 0x0074FE30, `CCPlaceable::SaveToStruct`
//! 0x0074D600), each over its base's ([`crate::world::state::object::saved`]).
//!
//! What happens, in order, as the exe has it:
//! - The save's read ([`load_from_struct`]): the object marked restored (no SPAWN), its state stored before anything
//!   else, then the base's fields, then MaxHealth and the health through their setters, Useable through
//!   `SetObjectInteractive` and IsBodyBag through `SetIsBodyBag` (each with the current value where the struct lacks
//!   the field), the corpse, the treasure, the lock, the plot giver through `SetPlotGiver`, the trap's detected byte
//!   and difficulties, and last the items, with the interactive byte as it was before them.
//! - The save's write ([`save_to_struct`]): the base's fields, the health, the state, Useable, IsBodyBag as `!= 0`, the
//!   corpse, the treasure, the lock, the plot giver, the items, the team, the interaction radius and the trap.
//! - The template's read and the instance's ([`read_fields`]): the base's fields, the records' fields the template has,
//!   the health through `SetCurrentHealth` whether it has it or not, MaxHealth, IsBodyBag, Useable over what the health
//!   did, Static's plot and DieWhenEmpty's lock on adding.
//!
//! Every field is named by its record's line or by a handle here; the struct's template places them, so the order of a
//! write is not the file's.

use super::{Container, Durability, Placeable};
use crate::game::Game;
use crate::save::labels;
use crate::world::World;
use crate::world::objects::placeables::set_placeable_current_health;
use crate::world::state::object::ObjectType;
use crate::world::state::object::saved::{self as object, LoadLists, SaveLists};
use crate::world::state::record::{self, Handle, Sink, Source, Width};

/// The save's struct template of a placeable.
pub const SAVE: &str = "PLC1";

/// A placeable's appearance as the exe holds it, a word (+0x4F0): the bits of the row its `placeable_types` reads take
/// (`MOVZX ECX, word ptr [EBP + 0x4F0]` at 0x00750857).
const APPEARANCE_WORD: i32 = 0xFFFF;

/// Its state (16100, +0x658), a row of its state controller: the template's and the instance's InitialState
/// (`ReadFieldINT` at 0x007506B4), the save's read with the current state as the default before the base (`GetUInt16`
/// at 0x0074FE5A), each stored with no transition; written always (`SetUInt16`).
pub const STATE: Handle<i32> = Handle::both("InitialState", Width::I32, labels::AREA_PLACEABLE_STATE, Width::U16);
/// Useable, its interactive byte (+0x42C): the template's and the instance's `ReadFieldBYTE` (0x007506D4), the save's
/// 16102 (`GetUInt8` at 0x0074FEDD), each handed to `SetObjectInteractive` as `!= 0`; written always.
pub const USEABLE: Handle<bool> = Handle::both("Useable", Width::U8, labels::AREA_PLACEABLE_USEABLE, Width::U8);
/// IsBodyBag (16601, +0x600): the save's byte, read with the current flag as `!= 0` for the default and handed to
/// `SetIsBodyBag` (0x0074FF15), written as `!= 0` (`SetUInt8`).
pub const BODY_BAG: Handle<i32> = Handle::saved(labels::IS_BODYBAG, Width::U8);
/// IsPlotGiver (16455, +0x25A): read where the struct has it and handed to `SetPlotGiver` (slot 0x188, 0x0075000B),
/// written where it has it.
pub const PLOT_GIVER: Handle<bool> = Handle::saved(labels::IS_PLOT_GIVER, Width::U8);
/// The trap's detected byte (16259, +0x5EC): read where the struct has it and stored (0x0075003B), its low byte written
/// where it has it (`MOV AL, byte ptr [EDI + 0x5ec]` at 0x0074D7D8).
pub const TRAP_DETECTED: Handle<i32> = Handle::saved(labels::OBJECT_TRAP_DETECTED, Width::U8);
/// Static (+0x620): a template's 1 makes the placeable plot (`ForScript_SetPlot(1)`, slot 0x164, at 0x00750748).
pub const STATIC: Handle<i32> = Handle::template("Static", Width::U8);
/// The Static value that makes a placeable plot (`CMP` with 1 at 0x0075073F).
const STATIC_MAKES_PLOT: i32 = 1;

/// `CCPlaceable::LoadFromStruct` (0x0074FE30): a placeable's save struct over the object its template and instance
/// made, in the function's order; nothing for an object that is not a placeable.
pub fn load_from_struct(game: &mut Game<'_>, id: u32, s: &dyn Source, lists: &mut dyn LoadLists) {
    if game.world.get(id).is_none_or(|o| o.kind != ObjectType::Placeable) {
        return;
    }
    game.world.mark_spawned(id); // spawnHandled = 1
    if let Some(p) = game.world.placeable_mut(id) {
        let state = STATE.read_save(s).unwrap_or(p.state());
        p.load(state);
    }
    object::load_from_struct(game, id, s, lists); // CALL 0x0074FE65
    let Some(p) = game.world.placeable_mut(id) else {
        return;
    };
    // MaxHealth through SetMaxHealth (slot 0x12C at 0x0074FE96, a plain store 0x00750F70), the current one the default.
    p.durability.max_health = Durability::MAX_HEALTH.read_save(s).unwrap_or(p.durability.max_health);
    // The health through `SetCurrentHealth(v, 1)` (slot 0x124 at 0x0074FEC6) whether the struct has it or not: below 1
    // an empty placeable is made not interactive, and the walk patch's lift finds no grid, the placeable not yet in its
    // area.
    let health = Durability::HEALTH.read_save(s).unwrap_or(p.durability.health);
    set_placeable_current_health(game, id, health);
    let interactive = game.world.standing(id).is_some_and(|o| o.interaction.interactive);
    let useable = USEABLE.read_save(s).unwrap_or(interactive);
    crate::game::effects::shimmer::set_object_interactive(game, id, useable); // CALL 0x0069BA70 at 0x0074FEEB
    let bag = game
        .world
        .placeable_mut(id)
        .map_or(0, |p| i32::from(p.container.is_body_bag != 0));
    let bag = BODY_BAG.read_save(s).unwrap_or(bag);
    crate::world::objects::placeables::set_is_body_bag(game.world, id, bag); // CALL 0x0074BD70 at 0x0074FF15
    let world = &mut *game.world;
    if let Some(giver) = PLOT_GIVER.read_save(s) {
        world.set_plot_giver(id, giver);
    }
    if let Some(p) = world.placeable_mut(id) {
        record::read_save(&mut p.container, s); // LootableObjectId, Rank, TreasureCategory, the corpse's appearance
        record::read_save(&mut p.lock, s); // PickLock
        if let Some(detected) = TRAP_DETECTED.read_save(s) {
            p.load_trap_detected(detected);
        }
        record::read_save(&mut p.trap, s); // DCDetectCheck, DCDisarmCheck
    }
    // The items (16223, its inventory's slot 0x18 at 0x007500AB) with the interactive byte taken before them
    // (0x0075008B) and put back after (0x007500AD): each item's add makes the placeable interactive, the marker kept.
    let interactive = game.world.standing(id).is_some_and(|o| o.interaction.interactive);
    lists.items(game, id);
    if let Some(o) = game.world.standing_mut(id) {
        o.interaction.interactive = interactive;
    }
}

/// `CCPlaceable::SaveToStruct` (0x0074D600): a placeable's fields set into a save's struct, each where the struct's
/// template has it; nothing for an object that is not a placeable.
pub fn save_to_struct(world: &World, id: u32, s: &mut dyn Sink, lists: &mut dyn SaveLists) {
    let (Some(_), Some(standing)) = (
        world.get(id).filter(|o| o.kind == ObjectType::Placeable),
        world.standing(id),
    ) else {
        return;
    };
    let fallback;
    let p = if let Some(p) = world.placeable(id) {
        p
    } else {
        fallback = Placeable::default();
        &fallback
    };
    object::save_to_struct(world, id, s, lists); // CALL 0x0074D60F
    record::write_save(&p.durability, s); // MaxHealth, Health: GetMaxHealth, GetHealth
    STATE.write_save(s, &p.state());
    USEABLE.write_save(s, &crate::world::interact::interactive(standing));
    BODY_BAG.write_save(s, &i32::from(p.container.is_body_bag != 0));
    record::write_save(&p.container, s); // LootableObjectId always; Rank, TreasureCategory, the appearance where it has them
    record::write_save(&p.lock, s); // PickLock where it has it
    PLOT_GIVER.write_save(s, &standing.map_marker.plot_giver);
    lists.items(world, id, s);
    record::write_save(&standing.allegiance, s); // TeamID always (+0x3C4)
    if let Some(at) = world.place(id) {
        object::INTERACTION_RADIUS.write_save(s, &at.interaction_radius);
    }
    TRAP_DETECTED.write_save(s, &p.trap_detected());
    record::write_save(&p.trap, s); // DCDetectCheck, DCDisarmCheck where it has them
}

/// `CCPlaceable::ReadFields` (0x00750370) over a template (`.utp`) or an area's instance, its base's part first
/// (`CCObject::ReadFields` 0x0069AAD0 at 0x007503C9): each field read with the current value as its default
/// (`CResGFF::ReadFieldBYTE` 0x00A36E90, `ReadFieldSHORT` 0x00A36F70, `ReadFieldINT` 0x00A37050), so a field the source
/// lacks sets nothing; nothing for an object that is not a placeable.
///
/// - The records' fields stored as read: AutoRemoveKey, KeyName, PickLock, KeyRequired (the lock), LocPopupText,
///   TrapDisarm, TrapDetection, TrapFlag (the trap), LootableObjectId, Rank, TreasureCategory (the container), RoomID1
///   and RoomID2.
/// - Health goes through `SetCurrentHealth` (0x0074E8E0, slot 0x124, at 0x00750491) whether the source has it or not,
///   its low word signed (`MOVSX` at 0x00750485): below 1 the placeable, which holds no item yet (the template's are
///   loaded at 0x00750973, after), is made not interactive. MaxHealth is stored as read (0x007504B9).
/// - Useable is read after it with the interactive byte as its default (0x007506D4) and stored as `!= 0` (SETNZ at
///   0x007506FF), so a template's Useable stands over the health's, and an instance's over the template's.
/// - Static of exactly 1 makes it plot, over the Plot the base read.
/// - DieWhenEmpty is stored, and one set also sets the not-to-be-added-to flag (+0x618, 0x0075081B).
///
/// - IsBodyBag through `SetIsBodyBag` (0x0074BD70), which hides a bag at once, and InitialState stored as read.
/// - BaseType (+0x638, a byte) from `placeable_types` at the row of the appearance's word (`MOVZX` of +0x4F0 at
///   0x00750857, `GetIntByRowId` at 0x00750873): the answer's low byte stored (0x0075087D), and nothing stored where
///   the row or its cell is not there (`JZ` at 0x00750877). The appearance is the one the object has at this read:
///   the host sets it from the template before.
///
/// Left, each the host's or not held:
/// - The marker `SetObjectInteractive` gives a usable placeable at this read: Useable is stored, and the marker comes
///   with the placeable's first state change or item; giving it here takes an effect id at every placeable's making, a
///   change of its own to compare with the game first.
/// - Static forced to 0 where +0x624 is 1 (0x0075072D): `InitFields` sets +0x624 to whether the object's id (+4) is -1
///   (0x0074EF1D), and every object of the world has an id.
/// - TrapDisarmable, TrapDetectable, TrapOneShot, TrapType, TrapCreator, ArtMode, Static's own word and GroundPile's:
///   nothing ported reads them.
/// - Appearance itself (`ReadFieldDWORD` with the current row as its default, kept as a word) and the other
///   `placeable_types` cells by it (the turn rate, the state controller), the walk patches and the template's items:
///   the host's, which needs the install's files.
pub fn read_fields(game: &mut Game<'_>, id: u32, s: &dyn Source) {
    if game.world.get(id).is_none_or(|o| o.kind != ObjectType::Placeable) {
        return;
    }
    object::read_fields(game.world, id, s); // CALL 0x0069AAD0 at 0x007503C9
    let Some(p) = game.world.placeable_mut(id) else {
        return;
    };
    record::read_template(&mut p.lock, s);
    record::read_template(&mut p.labels, s);
    record::read_template(&mut p.trap, s);
    record::read_template(&mut p.container, s);
    record::read_template(&mut p.rooms, s);
    let health = Durability::HEALTH.read_template(s).unwrap_or(p.durability.health);
    set_placeable_current_health(game, id, health); // CALL at 0x00750491
    let Some(p) = game.world.placeable_mut(id) else {
        return;
    };
    p.durability.max_health = Durability::MAX_HEALTH
        .read_template(s)
        .unwrap_or(p.durability.max_health);
    let bag = Container::IS_BODY_BAG
        .read_template(s)
        .unwrap_or(p.container.is_body_bag);
    crate::world::objects::placeables::set_is_body_bag(game.world, id, bag); // CALL 0x0074BD70 at 0x00750696
    let Some(p) = game.world.placeable_mut(id) else {
        return;
    };
    // InitialState stored as read, with the current state as its default (0x007506B4).
    p.state = STATE.read_template(s).unwrap_or(p.state());
    if let Some(die) = Container::DIE_WHEN_EMPTY.read_template(s) {
        p.container.die_when_empty = die;
        if die {
            p.container.cannot_add_items = true; // 0x0075081B
        }
    }
    let row = game.world.model_state(id).map_or(0, |m| m.appearance) & APPEARANCE_WORD;
    if let Some(base) = super::base_type_of(None, game.tables, || row)
        && let Some(p) = game.world.placeable_mut(id)
    {
        p.base_type = Some(base); // 0x0075087D
    }
    let Some(o) = game.world.standing_mut(id) else { return };
    o.interaction.interactive = USEABLE.read_template(s).unwrap_or(o.interaction.interactive);
    if STATIC.read_template(s) == Some(STATIC_MAKES_PLOT) {
        o.protection.plot = true;
    }
}
