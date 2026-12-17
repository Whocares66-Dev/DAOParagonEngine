use super::super::walk_patch;
use crate::game::Game;
use crate::game::effects::shimmer;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// `CCPlaceable::RefreshActionLabels` 0x0074C760 is [`refresh_action_labels`](crate::world::objects::placeables::refresh_action_labels), run at the state change
/// (0x0074FBAA), at the load's end (`FinishLoad` 0x0075298B, which the host's placeable load calls) and by the cursor's
/// rule ([`super::can_perform_placeable_action`], 0x006A88E2). `CCPlaceable::OnAnimEventProjectileLoad` 0x00751410 is
/// [`placeable_on_anim_event_projectile_load`](crate::world::objects::placeables::placeable_on_anim_event_projectile_load).
///
/// The sound a placeable plays when its container panel opens (`CCPlaceable::PlayOpenContainerSound` 0x0074C2B0, which
/// `GUIInventory::OnShow` 0x00731280 calls on the panel's container): placeable_types' (table 93) `OpenContainerSound`
/// (hash 0x98094859) at the placeable's appearance row (+0x4F0), when the cell is set. The exe starts it with
/// `ForScript_PlaySound` (0x005BC7F0) with no position, no loop and no parameters: a plain 2D event by name.
pub(crate) fn open_container_sound(data: &dyn Data, appearance: i32) -> Option<String> {
    let sound = crate::tables::placeable_types::open_container_sound(data, appearance);
    (!sound.is_empty()).then_some(sound)
}

/// A placeable's treasure rank (+0x6BC, `CCPlaceable::ReadFields` 0x00750370 stores the field Rank there at
/// 0x0075099B), a field of its own and not a creature's rank (+0x4B0, `Profile::rank`).
pub const TREASURE_RANK: &str = "placeable.container.treasure_rank";
/// A placeable's treasure category (+0x6C0, the field TreasureCategory), a field of its own and not a creature's
/// (+0xBD0, `Profile::treasure_category`).
pub const TREASURE_CATEGORY: &str = "placeable.container.treasure_category";

/// A placeable's saved body-bag flag (+0x600, `SetIsBodyBag` 0x0074BD70; SaveToStruct 0x0074D600 writes it as field
/// 0x40D9, non-zero as 1).
pub const IS_BODY_BAG: &str = "placeable.container.is_body_bag";
/// Part of `CCPlaceable::SetCurrentHealth`: `CCPlaceable::SetCurrentHealth` (0x0074E8E0, slot 73): at health below
/// 1 a placeable with no items is made not interactive (`SetObjectInteractive(0)`), and one whose type is removed
/// when dead (`IsRemovedWhenDead` 0x0074D1B0) has its walk patch taken out
/// ([`walk_patch::lift_walk_patch_at_death`]) and its collision off, which the host reads from the health
/// ([`super::placeable_shapes`]); then the health is stored. Anything not a placeable keeps the plain value.
///
/// The health is stored last (0x0074E92F), so `ApplyWalkPatch` (0x0074DBA0) tests the health before the call
/// (0x0074DBC3): a placeable already dead has no patch to take out, one alive loses it.
///
/// A save's load hands the saved health to it too (`CCPlaceable::LoadFromStruct` 0x0074FE30, `SetCurrentHealth(v,
/// 1)` through slot 0x124), before the placeable enters its area: the lift then finds no grid
/// (`World::apply_walk_patch`'s waiting placeable).
pub fn set_placeable_current_health(game: &mut Game<'_>, o: u32, health: i32) {
    let Some(p) = game.world.get(o) else { return };
    if p.kind == ObjectType::Placeable && health < 1 && game.world.holdings(o).is_none_or(is_inventory_empty) {
        shimmer::set_object_interactive(game, o, false); // CCObject::SetObjectInteractive(0) 0x0069BA70
    }
    let opened = walk_patch::lift_walk_patch_at_death(game, o, health); // CALL 0x0074DBA0 at 0x0074E91D
    if let Some(h) = game.world.placeable_mut(o) {
        h.collision_opened_by_death |= opened; // SetCollisionBlocking(0) at 0x0074E92A
        h.durability.health = health;
    }
}

/// Part of `CCPlaceable::OnItemAdded`: `CCPlaceable::OnItemAdded` (0x0074BE00): after `ItemPossessor::OnItemAdded`
/// (0x00763390: the item's holder noted, INVENTORY_ADDED raised, both the caller's `inventory_event`) the placeable
/// is made interactive again (`CCObject::SetObjectInteractive(1)` 0x0069BA70: the byte, then its marker by its slot
/// 0x94), so a container that went quiet empty answers to a use once it holds something, and shows the marker where
/// its state offers the opening. Nothing for any other possessor.
pub(crate) fn placeable_on_item_added(game: &mut Game<'_>, to: u32) {
    if game.world.get(to).is_some_and(|p| p.kind == ObjectType::Placeable) {
        shimmer::set_object_interactive(game, to, true);
    }
}

/// `CCPlaceable::IsInventoryEmpty` (0x006A4500): its item location holds no item.
pub fn is_inventory_empty(p: &crate::game::items::list_item_location::Holdings) -> bool {
    p.inventory.is_empty()
}

/// `CCPlaceable::SetIsBodyBag` (0x0074BD70): the visibility target and then the state at once, hidden for a flag and
/// shown without (0x0074BD7E, 0x0074BD87, and 0x0074BD99, 0x0074BDA2; `SetVisibilityImmediate` 0x00695C20 is the second
/// call), then the flag kept (+0x600). The visibility lock (+0x1C8) that would stop them is never 1
/// ([`crate::world::objects::scene::set_visibility_target`]).
pub fn set_is_body_bag(world: &mut World, o: u32, flag: i32) {
    if world.get(o).is_none_or(|p| p.kind != ObjectType::Placeable) {
        return;
    }
    crate::world::objects::scene::set_visibility_target(world, o, flag == 0);
    // 0x00695C34: SetVisibilityImmediate stores the shown state and its target alpha at once.
    crate::world::objects::scene::set_visibility_immediate(world, o, flag == 0);
    if let Some(h) = world.placeable_mut(o) {
        h.container.is_body_bag = flag;
    }
}
