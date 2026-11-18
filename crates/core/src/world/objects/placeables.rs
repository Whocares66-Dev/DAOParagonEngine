//! A placeable's other rules: its action labels, its model's arrival, its fields read from its template, its turn, its
//! use points, its body bag's visibility, its container's answers. Its state machine is [`super::placeable`], a door's
//! collision and fade [`super::door`].

use super::placeable::{placeable_action, state_of};
use crate::math::Mat4;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    /// `CCPlaceable::RefreshActionLabels` (0x0074C760): the two texts the pointer shows for the actions its state offers
    /// (`GetAction` 0 and 1), kept in the placeable's strings as `action_label` and `action_label_2`. Each is the
    /// text of its row of placeable_interactions (table 100): the `StrRef` (the `DisabledStrRef` for the first when
    /// `enabled` is clear) when that is set, else "?" and the row's `Label` (`DisabledLabel` likewise); an action of 0
    /// leaves its label empty. The second always reads the enabled columns. Nothing happens without the rules.
    pub fn refresh_action_labels(&mut self, o: u32, enabled: bool) {
        let Some(data) = self.game.tables else { return };
        let label = |id: i32, strref: &str, name: &str| -> String {
            if id == 0 {
                return String::new();
            }
            match data.m2da_int(100, strref, id, "").filter(|&s| s != 0) {
                Some(s) => data.string(s).unwrap_or_default(),
                None => format!("?{}", data.m2da_string(100, name, id, "").unwrap_or_default()),
            }
        };
        let (first, second) = (
            placeable_action(self.game.world, self.game.tables, o, 0),
            placeable_action(self.game.world, self.game.tables, o, 1),
        );
        let (s0, l0) = if enabled {
            ("StrRef", "Label")
        } else {
            ("DisabledStrRef", "DisabledLabel")
        };
        let texts = (label(first, s0, l0), label(second, "StrRef", "Label"));
        if let Some(p) = self.game.world.get_mut(o) {
            p.strings.insert("action_label", texts.0);
            p.strings.insert("action_label_2", texts.1);
        }
    }

    /// `CCPlaceable::OnModelReady` (0x00751FB0), which the model's load calls back (`OnModelReadyCallback` 0x007520E0) with
    /// whether it failed: a failed one does nothing. Else the model is placed at the placeable's place (+0x120, 0x00752007) and
    /// turned by its loaded quaternion (+0x140, 0x00752015, [`crate::world::state::object::Object::rotation`]) and given its type's
    /// `BlendTree` (placeable_types, hash 0x70F463FA, AnimBase slot 0x8C at 0x00752068): the host's drawing. Then the stored
    /// state is applied again with the instant flag (0x00752076, [`Functions::for_script_set_placeable_state`]), the use
    /// points are collected (`CollectNodePoints` 0x00751EA0 at 0x0075207D, [`Functions::collect_node_points`]), the activity
    /// is set to what `IsActive` answers (slot 0x140 at 0x00752096, `CCPlaceable::SetActive` 0x0074F200:
    /// `CCObject::SetActive` 0x00698CD0, [`crate::world::World::set_active`], which clears a deactivation pending and so
    /// leaves such a placeable inactive, then the walk patch) and the top height stored (+0x6C8,
    /// `GetModelTopHeight` 0x0074CC80, which [`super::get_height`] answers from the model's being made). The model-ready byte
    /// +0x6D4 it sets is read by nothing but the copy (0x007525A4).
    ///
    /// The model's entry to the scene (`AddToScene` 0x0074F7A0) comes with it: its collision mask taken and its patch
    /// stamped the first time ([`Functions::add_to_scene_walk_patch`]) before the state is applied and the activity set, so
    /// an inactive placeable's stamp is lifted again by its `SetActive(0)`; its door collision and fade last.
    pub fn on_model_ready(&mut self, o: u32, failed: bool) {
        if failed {
            return;
        }
        self.add_to_scene_walk_patch(o);
        let Some(state) = self.game.world.get(o).map(state_of) else {
            return;
        };
        // 0x00752071 `PUSH 0x1`: at once.
        self.for_script_set_placeable_state(o, state, true);
        self.collect_node_points(o); // 0x0075207D
        if let Some(active) = self.game.world.get(o).map(|p| p.is_active()) {
            // 0x00752096: the whole `SetActive`, not the byte alone.
            self.set_active(o, active);
        }
        // The model's entry to the scene (`AddToScene` 0x0074F7A0), which the host's drawing makes with its readiness: its
        // last act is the door's collision and fade (`UpdateDoorCollision(0)`).
        self.update_door_collision(o, false);
    }

    /// `CCPlaceable::CollectNodePoints` (0x00751EA0), run once as the placeable's model is made (`OnModelReady` 0x00751FB0 at
    /// 0x0075207D, the model by then placed at +0x120 and turned by +0x140): each use-point node of the model
    /// (`GetUsePointCount`, the model object's slot 0x128 at 0x00751EF1, then `GetUsePointNode`, slot 0x12C at 0x00751F1F, for
    /// each index in turn) gives its world translation and w (the node's slot 0x10 at 0x00751F2D,
    /// `ObjectNode::UpdateAndGetWorldTranslation` 0x0055DE20: the fourth column of its world matrix), and
    /// [`node_point`] of that is added to the placeable's list (+0x698, `push_back` at 0x00751F8B). The list is not emptied
    /// first, so a model made again adds its points after the ones held.
    ///
    /// The nodes are the host's ([`crate::world::game::Data::use_points`], in the model's frame), put through the
    /// placement the model was just given: the placeable's place and loaded quaternion.
    ///
    /// Left: a use-point node below a node the state's animation moves is taken where the model file rests it; the code
    /// read does not settle the pose the model object holds when its transforms are updated here (0x0055DE32).
    pub(crate) fn collect_node_points(&mut self, o: u32) {
        let Some(appearance) = self.game.world.get(o).map(|p| p.appearance) else {
            return;
        };
        let nodes = self.game.tables.map(|d| d.use_points(appearance)).unwrap_or_default();
        let Some(p) = self.game.world.get_mut(o) else { return };
        let placed = Mat4::from_quaternion_translation(p.rotation, p.position);
        p.creature.use_points.extend(
            nodes
                .into_iter()
                .map(|Vec3 { x, y, z }| node_point(placed.multiply_vector4([x, y, z, 1.0]))),
        );
    }

    pub(crate) fn state_of(&self, o: u32, key: &str, default: i32) -> i32 {
        self.game
            .world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }
}

/// HIDDEN_ROGUE, the ability `CCCreature::CanPerformPlaceableAction` (0x006A8860) asks for (0xFB4 = 4020) before a lock may be picked.
const HIDDEN_ROGUE: i32 = 0xFB4;
/// The lock level under which it may be picked (0x006A8860: placeable +0x5E0, signed, below 10000).
const PICK_LOCK_LIMIT: i32 = 10_000;
/// `placeable_interactions`' Unlock row (3), the one primary action 0x006A8860 tests (`CMP AX, 3`).
const ACTION_UNLOCK: i32 = 3;

/// `CCCreature::CanPerformPlaceableAction` (0x006A8860), what the pointer asks of the placeable under it (`GameModeExplore::
/// GetObjectCursorName` 0x0070CDA0, the controlled `creature`): `action` is the placeable's primary action (`GetAction` 0).
/// Any action but Unlock is enabled; an Unlock is enabled when the placeable needs no key (+0x5E4 clear) and its lock is
/// under 10000 and the creature has HIDDEN_ROGUE, else when the key tagged as the placeable's (+0x574) is in the creature's
/// backpack (`FindByTag` with the tag as it stands, an empty one too, compared with case). It always ends with
/// `RefreshActionLabels(enabled)` (0x006A88E2), so the placeable's two label texts take the disabled variants while it
/// cannot be done.
pub fn can_perform_placeable_action(
    world: &mut World,
    data: Option<&dyn Data>,
    creature: u32,
    placeable: u32,
    action: i32,
) -> bool {
    let enabled = placeable_action_enabled(world, creature, placeable, action);
    // Every path ends in `RefreshActionLabels(placeable, enabled)` (0x006A88E2).
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = data;
    f.refresh_action_labels(placeable, enabled);
    enabled
}

fn placeable_action_enabled(world: &World, creature: u32, placeable: u32, action: i32) -> bool {
    // The primary action is asked of slot 0x100 with 0 (0x006A8875), whatever key is held: the caller (0x0070CDA0) asks this only
    // when the secondary key is up.
    if action != ACTION_UNLOCK {
        return true;
    }
    let (Some(p), Some(c)) = (world.get(placeable), world.get(creature)) else {
        return false;
    };
    let state = |k: &str| p.state.get(k).copied().unwrap_or(0);
    if state("key_required") == 0 && state("pick_lock_level") < PICK_LOCK_LIMIT && c.abilities.holds(HIDDEN_ROGUE) {
        return true;
    }
    // `FindByTag` is given the tag as it stands, an empty one too (0x006A88CD): no emptiness filter. Each item's tag (+0xB8) is
    // compared exactly, with case (`std::operator==` 0x004C0DE0 at 0x00761408, a `wstring::compare`).
    let key = p.strings.get("key_tag").map_or("", |k| k.as_str());
    world
        .backpack(creature)
        .iter()
        .any(|i| world.get(*i).is_some_and(|i| i.tag == key))
}

/// `CCPlaceable::RefreshActionLabels` 0x0074C760 is [`Functions::refresh_action_labels`], run at the state change (0x0074FBAA), at
/// the load's end (`FinishLoad` 0x0075298B, which the host's placeable load calls) and by the cursor's rule
/// ([`can_perform_placeable_action`], 0x006A88E2). `CCPlaceable::OnAnimEventProjectileLoad` 0x00751410 is
/// [`Functions::placeable_on_anim_event_projectile_load`].
///
/// The sound a placeable plays when its container panel opens (`CCPlaceable::PlayOpenContainerSound` 0x0074C2B0, which
/// `GUIInventory::OnShow` 0x00731280 calls on the panel's container): placeable_types' (table 93) `OpenContainerSound` (hash
/// 0x98094859) at the placeable's appearance row (+0x4F0), when the cell is set. The exe starts it with
/// `ForScript_PlaySound` (0x005BC7F0) with no position, no loop and no parameters: a plain 2D event by name.
pub(crate) fn open_container_sound(data: Option<&dyn Data>, appearance: i32) -> Option<String> {
    data?
        .m2da_string(93, "OpenContainerSound", appearance, "")
        .filter(|s| !s.is_empty())
}

/// `GdaTables::AnimTypeHasFlag` (0x005CA610): true where the animation row is not 0 and the Animations table's `Type` column
/// (worksheet 0, `CRules::GetInt(0, row, 0x12A02374)`) has a bit of the mask; `CCObject::IsAnimationLooping` (0x00695390) asks
/// it with mask 1 of an object with no animation base.
pub(crate) fn anim_type_has_flag(data: &dyn Data, row: i32, mask: i32) -> bool {
    row != 0 && data.m2da_int(0, "Type", row, "").is_some_and(|t| t & mask != 0)
}

/// `CCPlaceable::IsPickable` (slot 0x190, 0x00750ED0): the interactive byte (+0x42C) with its rooms' state (+0x6E4) in view
/// ([`crate::world::rooms::placeable_room_in_view`]), which the pick asks of a placeable before slot 0x194 ([`super::placeable::is_usable_now`]). An
/// absent interactive flag reads as interactive.
pub fn is_pickable(o: &crate::world::state::object::Object) -> bool {
    crate::world::interact::interactive(o) && crate::world::rooms::placeable_room_in_view(o)
}

/// The constructor's defaults a placeable's state starts from (`CCPlaceable::InitFields` 0x0074EA90): AutoRemoveKey (+0x5E8) 1
/// and PickLock (+0x5E0) 10, which its template or the scripts then replace, and the container's not-to-be-added-to flag
/// (+0x618, [`crate::game::items::loot::CANNOT_ADD`]) 1 (0x0074EC94), which only `OpenInventory` clears (with its bCanAddItems): so a
/// container emptied before it is ever opened so is made not interactive (`HandleEmptiedContainer` 0x0074E710). The save does
/// not keep it (`SaveToStruct` 0x0074D600 writes no +0x618), so a loaded placeable starts from it again. (InitFields also sets
/// TrapDisarmable (+0x5F8), TrapDetectable (+0x62C), TrapOneShot (+0x630) and the bytes +0x610, +0x61C to 1, TrapType (+0x64C)
/// to 0xFF, TrapCreator (+0x660) to -1, the byte +0x640 to 5 and the darkness state +0x6E4 to 1: nothing here reads those yet.
/// LootableObjectId (+0x664) -1 is an absent "body_bag_of", the rooms (+0x6A8, +0x6AC) -1 none, the health (+0x66C), turn rate
/// (+0x63C) and treasure (+0x6BC, +0x6C0) 0 an absent state. The constructor 0x00750CE0 adds only the attribute +0x444 true and
/// +0x6D4 0, read against it 2026-11-06.)
pub(crate) fn init_fields(state: &mut std::collections::HashMap<&'static str, i32>) {
    state.insert("auto_remove_key", 1);
    state.insert("pick_lock_level", 10);
    state.insert(crate::game::items::loot::CANNOT_ADD, 1);
}

/// `CCPlaceable::ReadFields` (0x00750370) over a placeable's template, the pass its making runs on the object as the
/// constructor left it: the fields the function itself reads, as the state they set, in its order. `field` gives a field of the
/// template's struct by its label, none where the struct has none: each is read with the object's current value as its default
/// (`CResGFF::ReadFieldBYTE` 0x00A36E90, `ReadFieldSHORT` 0x00A36F70, `ReadFieldINT` 0x00A37050), so a field the template lacks
/// sets nothing. A byte field keeps its low byte, Health and MaxHealth their low word signed (`MOVSX` at 0x00750485, 0x007504B9).
///
/// - AutoRemoveKey (+0x5E8), PickLock (+0x5E0), KeyRequired (+0x5E4), TrapDisarm (+0x648, the label at 0x00B1BED0), TrapDetection
///   (+0x644, 0x00B1BEC0), TrapFlag (+0x628), Rank (+0x6BC, the label at 0x00B10754: the treasure rank, which
///   GetPlaceableTreasureRank reads) and TreasureCategory (+0x6C0) are stored as read.
/// - Health goes through `SetCurrentHealth` (0x0074E8E0, slot 0x124, at 0x00750491) whether the template has it or not, the
///   constructor's 0 where it has none: below 1 the placeable, which holds no item yet (the template's are loaded at 0x00750973,
///   after), is made not interactive. Useable is read after it with that byte as its default (0x007506D4), so a template's Useable
///   stands over it, and so does the instance's, which every placed one has.
/// - IsBodyBag is `SetIsBodyBag`'s flag (0x0074BD70, at 0x00750696).
/// - Static (+0x620) of exactly 1 makes it plot (`ForScript_SetPlot(1)`, slot 0x164, at 0x00750748), over the Plot
///   `CCObject::ReadFields` (0x0069AAD0) read before.
/// - DieWhenEmpty (+0x614) is [`crate::game::items::loot::DESTROY_WHEN_EMPTY`], and one set also sets the not-to-be-added-to flag
///   (+0x618, 0x0075081B).
///
/// The host reads what is not a whole number or needs its files: KeyName, LocPopupText, Appearance and the `placeable_types`
/// cells by it (BaseType, [`turn_rate`], the state controller), the walk patches and the template's items. `CCObject`'s own
/// fields (GroupId, TeamId, Plot and the rest) are its reader's.
///
/// Left:
/// - The instance's pass (flag 2, 0x0074F0FA) is [`crate::world::area::instance_state`]: an instance has only the fields that
///   lists (DAOLib dev/PLACEABLES.md, the survey of 238 `.are` files), and its Useable stands over what `SetCurrentHealth` does
///   to the interactive byte in that pass.
/// - `SetIsBodyBag`'s hiding of a placeable whose template says IsBodyBag ([`set_is_body_bag`]): the flag alone is kept, since
///   the code read here does not settle what the making's `SetActive` then shows of it.
/// - Static forced to 0 where +0x624 is 1 (0x0075072D): `InitFields` sets +0x624 to whether the object's id (+4) is -1
///   (0x0074EF1D), and every object of the world has an id.
/// - TrapDisarmable (+0x5F8), TrapDetectable (+0x62C), TrapOneShot (+0x630), TrapType (+0x64C), TrapCreator (+0x660), ArtMode
///   (+0x4F2), Static's own word (+0x620) and GroundPile's (+0x5FC, set to 1 whatever is read, 0x0075083E): nothing ported
///   reads them, so they are no state yet.
/// - InitialState (+0x658), RoomID1 and RoomID2 (+0x6A8, +0x6AC) from a template: no `.utp` has an InitialState and every
///   instance has all three (DAOLib dev/PLACEABLES.md), which the host sets from the instance. LootableObjectId (+0x664) is an
///   object's id, which a save gives (`LoadFromStruct` 0x0074FE30) and a template cannot.
pub fn read_fields(field: &dyn Fn(&str) -> Option<i64>) -> Vec<(&'static str, i32)> {
    let byte = |label: &str| field(label).map(|v| i32::from(v as u8));
    let short = |label: &str| field(label).map(|v| i32::from(v as i16));
    let int = |label: &str| field(label).map(|v| v as i32);
    let mut state: Vec<(&'static str, i32)> = Vec::new();
    let mut put = |key: &'static str, value: Option<i32>| state.extend(value.map(|v| (key, v)));

    put("auto_remove_key", byte("AutoRemoveKey"));
    let health = short("Health");
    if health.unwrap_or(0) < 1 {
        put("interactive", Some(0)); // SetCurrentHealth's SetObjectInteractive(0), 0x0074E905
    }
    put("health", health);
    put("max_health", short("MaxHealth"));
    put("trap_disarm_difficulty", int("TrapDisarm"));
    put("trap_detection_difficulty", int("TrapDetection"));
    put(crate::game::traps::TRAP_FLAG, byte("TrapFlag"));
    put(IS_BODY_BAG, byte("IsBodyBag"));
    put("interactive", byte("Useable").map(|v| i32::from(v != 0))); // SETNZ at 0x007506FF
    if byte("Static") == Some(1) {
        put("plot", Some(1));
    }
    put("pick_lock_level", int("PickLock"));
    put("key_required", byte("KeyRequired"));
    let die_when_empty = byte("DieWhenEmpty");
    put(crate::game::items::loot::DESTROY_WHEN_EMPTY, die_when_empty);
    if die_when_empty.is_some_and(|v| v != 0) {
        put(crate::game::items::loot::CANNOT_ADD, Some(1));
    }
    put(TREASURE_RANK, int("Rank"));
    put(TREASURE_CATEGORY, int("TreasureCategory"));
    state
}

/// A placeable's treasure rank (+0x6BC, `CCPlaceable::ReadFields` 0x00750370 stores the field Rank there at 0x0075099B),
/// a field of its own and not a creature's rank (+0x4B0, the state "rank").
pub const TREASURE_RANK: &str = "treasure_rank";
/// A placeable's treasure category (+0x6C0, the field TreasureCategory), a field of its own and not a creature's
/// (+0xBD0, the state "treasure_category").
pub const TREASURE_CATEGORY: &str = "placeable_treasure_category";

/// A placeable's saved body-bag flag (+0x600, `SetIsBodyBag` 0x0074BD70; SaveToStruct 0x0074D600 writes it as field 0x40D9, non-zero as 1).
pub const IS_BODY_BAG: &str = "is_body_bag";
/// The angle a placeable is turning to (+0x6DC, `SetFacingAngle` 0x0074BB10), as the bits of the f32 (the state keeps ints).
const TURN_TARGET: &str = "turn_target_bits";
/// Whether it is turning (+0x6E0).
const TURNING: &str = "turning";
impl Functions<'_> {
    /// Part of `CCPlaceable::SetCurrentHealth`: `CCPlaceable::SetCurrentHealth` (0x0074E8E0, slot 73): at health below 1 a placeable with no items is made not interactive
    /// (`SetObjectInteractive(0)`), and one whose type is removed when dead (`IsRemovedWhenDead` 0x0074D1B0) has its walk patch taken
    /// out ([`Functions::lift_walk_patch_at_death`]) and its collision off, which the host reads from the health
    /// ([`placeable_shapes`]); then the health is stored. Anything not a placeable keeps the plain value.
    ///
    /// The health is stored last (0x0074E92F), so `ApplyWalkPatch` (0x0074DBA0) tests the health before the call
    /// (0x0074DBC3): a placeable already dead has no patch to take out, one alive loses it.
    pub(super) fn set_placeable_current_health(&mut self, o: u32, health: i32) {
        let Some(p) = self.game.world.get(o) else { return };
        if p.kind == ObjectType::Placeable && health < 1 && is_inventory_empty(p) {
            crate::game::effects::shimmer::set_object_interactive(&mut self.game, o, false); // CCObject::SetObjectInteractive(0) 0x0069BA70
        }
        self.lift_walk_patch_at_death(o, health); // CALL 0x0074DBA0 at 0x0074E91D
        if let Some(p) = self.game.world.get_mut(o) {
            p.state.insert("health", health);
        }
    }

    /// Part of `CCPlaceable::OnItemAdded`: `CCPlaceable::OnItemAdded` (0x0074BE00): after `ItemPossessor::OnItemAdded` (0x00763390: the item's holder noted, INVENTORY_ADDED
    /// raised, both the caller's `inventory_event`) the placeable is made interactive again (`CCObject::SetObjectInteractive(1)`
    /// 0x0069BA70: the byte, then its marker by its slot 0x94), so a container that went quiet empty answers to a use once
    /// it holds something, and shows the marker where its state offers the opening. Nothing for any other possessor.
    pub(crate) fn placeable_on_item_added(&mut self, to: u32) {
        if self.game.world.get(to).is_some_and(|p| p.kind == ObjectType::Placeable) {
            crate::game::effects::shimmer::set_object_interactive(&mut self.game, to, true);
        }
    }
}

impl Functions<'_> {
    /// `CCPlaceable::OnAnimEventProjectileLoad` (0x00751410), the animation event "Projectile Load" of a placeable that shoots:
    /// the first item of its inventory, in its order (`ItemIteratorHandle` 0x007641D0, the loop 0x0075146F..0x007514D2), whose
    /// base item's bitm_base `Projectile` (column 0x15032BB, `CRules::GetInt` on table 6 at 0x007514B8) is not 0 gives the
    /// projectile: that prj_base row (+0x4A4), the placeable as its owner (+0x4BC), the item's base item (+0x4B0) and its local
    /// `ITEM_CRUST` (well-known variable 10, `ForScript_GetLocalInt` at 0x007514EB) as its crust (+0x4AC). It is put on the
    /// placeable's projectile queue (`CCObject::GetProjectileQueue` 0x006984F0, the push at 0x0075156C; no look-at, which is a
    /// creature's) and added in the placeable's area (`CCObject::GetArea` 0x00695CD0, `AddProjectile` 0x00679EA0 at 0x0075158C;
    /// `CProjectile::Start` 0x007E8700 takes the controlled creature's where that is none, `Functions::add_projectile`). Its id, none where no item has a
    /// projectile: nothing is made.
    ///
    /// The function writes no target, point or source and does not launch it (+0x448 stays the constructor's 0): it is held,
    /// not flown (`crate::game::effects::projectiles::fly_projectiles`), until a launch pops the queue. Left to their own ports: the
    /// placeable's animation event that calls this (the host raises only a placeable's sound events) and its launch.
    pub fn placeable_on_anim_event_projectile_load(&mut self, o: u32) -> Option<u32> {
        let p = self.game.world.get(o)?;
        let (item, kind) = p.inventory.iter().find_map(|&item| {
            let row =
                crate::game::items::inventory::base_column(self.game.world, self.game.tables(), item, "Projectile")
                    .unwrap_or(0);
            (row != 0).then_some((item, row))
        })?;
        let crust = self
            .game
            .world
            .get(item)
            .and_then(|i| i.locals.ints.get("ITEM_CRUST").copied())
            .unwrap_or(0);
        let base_item = crate::game::items::inventory::item(self.game.world, item).map_or(0, |i| i.base_item);
        // Its own area (`GetArea`); the start takes the controlled creature's where that is none (`add_projectile`).
        let area = self
            .game
            .world
            .get(o)
            .map_or(crate::scripting::value::OBJECT_INVALID, |p| p.area);
        // The constructor's source: nothing here writes it; the start hangs the model on its owner's hold node
        // (`AttachToHoldNode` 0x007E6F70, the host's).
        let source = crate::game::effects::projectiles::CONSTRUCTED_SOURCE;
        let id = crate::game::effects::projectiles::add_projectile(
            self.game.world,
            self.game.tables,
            kind,
            area,
            source,
            |p| {
                p.owner = o;
                p.base_item = base_item;
                p.crust = crust;
            },
        );
        if let Some(p) = self.game.world.get_mut(o) {
            p.creature.loaded.queue.push(id);
        }
        Some(id)
    }
}

/// `CCPlaceable::IsInventoryEmpty` (0x006A4500): its item location holds no item.
pub fn is_inventory_empty(p: &crate::world::state::object::Object) -> bool {
    p.inventory.is_empty()
}

/// Part of `CCPlaceable::ShouldShowInteractiveEffect`: `CCPlaceable::ShouldShowInteractiveEffect` (0x0074E940): an interactive placeable that holds items and whose primary action
/// (`GetAction(0)`, slot 0x100) is 3 or 0xB shows the interactive sparkle (`FinishLoad` 0x007528D0 adds it, or removes the innate
/// effects, by this). Anything else does not.
pub fn placeable_should_show_interactive_effect(world: &World, data: Option<&dyn Data>, o: u32) -> bool {
    let Some(p) = world.get(o).filter(|p| p.kind == ObjectType::Placeable) else {
        return false;
    };
    crate::world::interact::interactive(p)
        && !is_inventory_empty(p)
        && matches!(placeable_action(world, data, o, 0), 3 | 0xB)
}

/// Part of `CCPlaceable::SetFacingAngle`: `CCPlaceable::SetFacingAngle` (0x0074BB10): the angle a placeable is to turn to (the engine's, degrees), turning begun; `placeable_turn`
/// does the turning each update.
pub fn placeable_set_facing_angle(world: &mut World, o: u32, angle: f32) {
    if let Some(p) = world.get_mut(o).filter(|p| p.kind == ObjectType::Placeable) {
        p.state.insert(TURN_TARGET, angle.to_bits() as i32);
        p.state.insert(TURNING, 1);
    }
}

/// `placeable_types`, m2da table 93.
const PLACEABLE_TYPES: i32 = 93; // 0x00750370 finds the table

/// A placeable's turn rate in degrees a second (+0x63C): the constructor's 0 (`InitFields` 0x0074EA90 at 0x0074EC7C), replaced when
/// `ReadFields` (0x00750370, at 0x007508BF) finds the cell: `placeable_types` (table 93) `TurnRate` (hash 0x5F75A070, a float) at the
/// row of the placeable's Appearance (+0x4F0). Only the core's Ballista 2 row gives one (20); a placeable told to turn with none
/// takes its angle at once.
pub(crate) fn turn_rate(data: Option<&dyn Data>, appearance: i32) -> f32 {
    data.and_then(|d| d.m2da_float(PLACEABLE_TYPES, "TurnRate", appearance, ""))
        .unwrap_or(0.0)
}

/// The angle left under which a placeable's turn is over (the float at 0x00B1BC9C, 1e-6, compared at 0x0074CED8).
const TURN_DONE: f32 = 1e-6;

/// `CCPlaceable::UpdateTurn` (0x0074CE50, run from its update): while turning (+0x6E0), the angle left to the target (+0x6DC)
/// is wrapped into -180..180 with both ends kept (`Angle::Wrap` 0x004EDD70, so a half turn left of exactly 180 turns the positive
/// way). At or under 1e-6, or not a number (0x0074CEE3 taken on unordered), or with a turn rate (+0x63C) that is not above 0
/// (0x0074CEF0, unordered too), the turn ends on the target itself; else the placeable turns by the rate times `dt`, no further
/// than the angle left (0x0074CEFB), the way of its sign (0x0074CF1D). The facing is set (`SetOrientation`) on every update that
/// is turning.
pub fn placeable_update_turn(world: &mut World, data: Option<&dyn Data>, o: u32, dt: f32) {
    let Some(p) = world.get_mut(o).filter(|p| p.kind == ObjectType::Placeable) else {
        return;
    };
    if p.state.get(TURNING).copied().unwrap_or(0) == 0 {
        return;
    }
    let target = f32::from_bits(p.state.get(TURN_TARGET).copied().unwrap_or(0) as u32);
    let rate = turn_rate(data, p.appearance);
    // `Angle::Wrap(target - facing, -180, 180)` (CALL 0x004EDD70 at 0x0074CEAE): into [-180, 180], both ends kept.
    use crate::math::angle::{HALF_TURN, wrap_degrees};
    let left = wrap_degrees(target - p.facing(), -HALF_TURN, HALF_TURN);
    // 0x0074CEDE `TEST AH, 0x41` and 0x0074CEED `TEST AH, 0x5; JP`: an unordered compare ends the turn as well.
    let done = left.is_nan() || left.abs() <= TURN_DONE || rate.is_nan() || rate <= 0.0;
    let at = if done {
        p.state.insert(TURNING, 0);
        target
    } else {
        let step = (rate * dt).min(left.abs());
        p.facing() + step.copysign(left)
    };
    p.set_facing(at);
}

/// `CCPlaceable::AIUpdate` (0x0074D8C0, slot 0x160, the client pass's update of a placeable, every unpaused frame): its
/// rooms' state worked out, its shown-in-room flag (+0x23C) set from it and the state stored.
///
/// - The state (0 where the placeable is in no area, `CCObject::Area` 0x00695180 null at 0x0074D8DD): with +0x610 set, the
///   state (+0x100) of the room it stands in (+0x150, `stands_in`: the host's `CCObject::UpdateRoom`, whose `SetRoom`
///   0x00695D10 keeps the room at +0x41C and its id at +0x150 together), 0 with none; with +0x610 clear, from its RoomIDs
///   (+0x6A8 first, then +0x6AC; -1 none, and 0 for one that names no room of the area, `CCArea::GetRoomById` 0x0067B430
///   null at 0x0074D97F and 0x0074D99C): [`InView`](crate::world::rooms::RoomSeen::InView) where either is in view, else
///   [`SeenBefore`](crate::world::rooms::RoomSeen::SeenBefore) where either was seen before, else
///   [`NeverSeen`](crate::world::rooms::RoomSeen::NeverSeen) (0x0074D9A4-0x0074D9C2).
/// - +0x610 is `!door`: `InitFields` (0x0074EA90) sets it at 0x0074EC9A and `SetLocation` (0x00750B10) clears it at
///   0x00750C47, right after it registers the placeable as a door between its rooms (`RegisterDoorBetweenRooms` 0x0068C190,
///   CALL at 0x00750C39); nothing else writes it but the copy (0x00752373). So `door` is whether the placeable is a
///   registered door ([`crate::world::rooms::door_of`], which reads the install's state table and so is the host's to ask):
///   a placeable with RoomIDs that is no door goes by the room it stands in.
/// - The flag (slot +0x134, `CCPlaceable::SetShownInRoom` 0x0074BDC0, [`crate::world::creature::room_visibility::set_shown_in_room`]): set for a state other
///   than 0 (0x0074D9F7), unless +0x610 is set and the placeable has no room (+0x41C null, 0x0074D9D9-0x0074D9E9), cleared
///   otherwise (0x0074DA10). So a placeable is drawn, and its effects emit, in a room in view or seen before.
/// - The state stored (`SetRoomSeenState` 0x0074BDE0, CALL at 0x0074DA19; [`crate::world::rooms::room_seen_state`]), which its slot 0x1A4 asks
///   ([`crate::world::rooms::placeable_room_in_view`]).
///
/// INFERRED (#169): an area whose rooms the host does not hide (`rooms.engaged` clear: outdoors, a level of no rooms, or no
/// party in one) has every room in view; and the layout chunk a placeable stands in where it is over no room
/// ([`crate::world::rooms::LAYOUT_CHUNK`], whose +0x100 the host does not keep) is in view, as its darkness is 0.
///
/// Done elsewhere: its animation events (`DispatchAnimationEvents` 0x0069A600, at 0x0074D8C9) are the app's clip readers;
/// the repeat byte +0x6CD cleared (0x0074D9D0) is [`crate::game::traps::PlaceableCollisions`]'s once a frame; the fade applied
/// to a placeable shown (`ApplyFade` 0x00695080, at 0x0074D9FD) is the app's drawing of the stored fade; its turn
/// (`UpdateTurn` 0x0074CE50, at 0x0074DA28) is [`placeable_update_turn`], run in the placeable's world update.
///
/// - The darkness: with +0x610 set and a room, the room's darkness now (its slot +0x6C, `CRoom::GetDarknessLevel`
///   0x005D33E0, [`crate::world::rooms::RoomVisibility::darkness_of_room`]) against the one kept (+0x65C,
///   [`room_darkness`]): beyond [`DARKNESS_TOLERANCE`] (`Math::IsWithinTolerance` 0x004EDDE0 at 0x0074D932) it is kept and
///   answered, for the host to give its model's tint alpha (`GetModelObject` 0x006958D0, slot +0x110 =
///   `Object::SetTintAlpha` 0x00546970 at 0x0074D95A, [`crate::rendering::scene_object::ObjectTint::set_tint_alpha`]); none otherwise.
pub fn placeable_ai_update(
    world: &mut World,
    rooms: &crate::world::rooms::RoomVisibility,
    o: u32,
    door: bool,
    stands_in: Option<i32>,
) -> Option<f32> {
    use crate::world::rooms::{
        ROOM_1, ROOM_2, ROOM_SEEN_STATE, RoomSeen::InView, RoomSeen::NeverSeen, RoomSeen::SeenBefore,
    };
    let p = world.get(o).filter(|p| p.kind == ObjectType::Placeable)?;
    let in_area = world.get(p.area).is_some_and(|a| a.kind == ObjectType::Area);
    // The room +0x150 names, as the area is asked for it (0x0074D8F6): a door does not ask.
    let own_room = stands_in.filter(|_| in_area && !door);
    let state = if !in_area {
        NeverSeen
    } else if door {
        // 0x0074D978 and 0x0074D995, each room's +0x100 (0x0074D981, 0x0074D99E).
        let [a, b] = [ROOM_1, ROOM_2].map(|k| match p.state.get(k).copied().unwrap_or(-1) {
            -1 => NeverSeen,
            _ if !rooms.engaged => InView, // INFERRED (see the doc)
            room => rooms.state.get(&room).copied().unwrap_or(NeverSeen),
        });
        if a == InView || b == InView {
            InView
        } else if a == SeenBefore || b == SeenBefore {
            SeenBefore
        } else {
            NeverSeen
        }
    } else {
        // The room's +0x100 at 0x0074D95C; in view where the host keeps none for it, INFERRED (see the doc).
        own_room.map_or(NeverSeen, |room| rooms.state_of(room).unwrap_or(InView))
    };
    // 0x0074D905-0x0074D95A: the darkness of the room a +0x610 placeable stands in, given to its model on a change.
    let kept = room_darkness(p);
    let tint_alpha = own_room
        .and_then(|room| rooms.darkness_of_room(Some(room)))
        .filter(|d| !crate::world::area::within_tolerance(*d, kept, DARKNESS_TOLERANCE));
    // 0x0074D9D9-0x0074D9E9: +0x41C is the room `stands_in` names (`SetRoom` 0x00695D10 writes both together).
    let shown = state != NeverSeen && (door || stands_in.is_some());
    crate::world::creature::room_visibility::set_shown_in_room(world, o, shown);
    if let Some(p) = world.get_mut(o) {
        if let Some(d) = tint_alpha {
            p.state.insert(ROOM_DARKNESS, d.to_bits() as i32); // 0x0074D944
        }
        p.state.insert(ROOM_SEEN_STATE, state.number());
    }
    tint_alpha
}

/// The script object state key of a placeable's kept room darkness (`CCPlaceable` +0x65C, a float's bits), which
/// [`placeable_ai_update`] compares and keeps.
pub const ROOM_DARKNESS: &str = "room_darkness";

/// How far a placeable's room darkness may move before its model is given it again: the float 1e-6 at 0x00B1BC9C,
/// loaded at 0x0074D912.
pub const DARKNESS_TOLERANCE: f32 = 1e-6;

/// A placeable's kept room darkness (+0x65C): 0.0 as `InitFields` (0x0074EA90, FLDZ at 0x0074EE0C) leaves it, until
/// [`placeable_ai_update`] keeps another.
pub fn room_darkness(p: &crate::world::state::object::Object) -> f32 {
    p.state
        .get(ROOM_DARKNESS)
        .map_or(0.0, |bits| f32::from_bits(*bits as u32))
}

/// The label of a use-point node's struct in a model file (`.mmh`): `usrp`, the four bytes of 0x70727375, for which the
/// model's reader runs `GraphicsStructures::ReadUsePointBlueprint` (0x00590CF0; the compare at 0x00590E53).
pub const USE_POINT_NODE: &str = "usrp";

/// A model file's node, as much of it as places the model's use points: its parent's index in the file's order (a
/// parent is before its children), whether it is a use-point node ([`USE_POINT_NODE`]), and its own translation, rotation
/// and scale under its parent (`ObjectNodeBlueprint::InitNode` 0x00572230 copies the three to the node).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelNode {
    pub parent: Option<usize>,
    pub use_point: bool,
    pub translation: Vec3,
    pub rotation: crate::math::Quat,
    pub scale: f32,
}

/// Where a model's use-point nodes are in the model's own frame, at rest, in the file's order: what the host answers
/// [`Data::use_points`](crate::world::game::Data::use_points) with, for `CCPlaceable::CollectNodePoints` (0x00751EA0) to
/// place. Each node's place is its translation scaled and turned by its parents' and added to its parent's place.
pub fn use_points_of_model(nodes: &[ModelNode]) -> Vec<Vec3> {
    use crate::math::Quat;
    // Each node's place, turn and scale in the model's frame.
    let mut placed: Vec<(Vec3, Quat, f32)> = Vec::with_capacity(nodes.len());
    let mut points = Vec::new();
    for node in nodes {
        let (at, turn, scale) =
            node.parent
                .and_then(|p| placed.get(p).copied())
                .unwrap_or((Vec3::ZERO, Quat::IDENTITY, 1.0));
        let own = at + turn.rotate(node.translation * scale);
        if node.use_point {
            points.push(own);
        }
        placed.push((own, turn * node.rotation, scale * node.scale));
    }
    points
}

/// The point `CCPlaceable::CollectNodePoints` (0x00751EA0) keeps of a node's world translation and w (x, y, z, w): the
/// three divided by the w, by the float reciprocal (0x00751F52 `FDIVRP`, then the three `FMUL`s from 0x00751F64); a w
/// equal to 0 leaves them as they are (0x00751F45 `FUCOM` against 0, 0x00751F4E `JNP` taken only when equal, 0x00751F58
/// `FLD1`), and one that is not a number divides like any other.
pub fn node_point([x, y, z, w]: [f32; 4]) -> Vec3 {
    let k = if w == 0.0 { 1.0 } else { 1.0 / w };
    Vec3::new(k * x, k * y, k * z)
}

/// `CCPlaceable::GetNearestPointInList` (0x0074F650): of the placeable's use points (+0x698, `CollectNodePoints` 0x00751EA0,
/// [`crate::game::combat::CreatureData::use_points`]) the one nearest `from`; with none, the placeable's own place.
pub fn nearest_use_point(placeable_at: Vec3, points: &[Vec3], from: Vec3) -> Vec3 {
    points
        .iter()
        .copied()
        .map(|p| (p, p.distance_squared(from)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(placeable_at, |(p, _)| p)
}

/// Where `CommandJumpToObject` (`CSSubActionHandler::JumpToObject` 0x007A3DC0, its placeable branch) puts a creature sent to a
/// placeable, before the safe-location search, and the way it faces: the placeable's use point nearest the placeable's own place
/// (its own place where its model has none), turned to face the placeable: the way from the point to the placeable made unit
/// (`Vector3::Normalized` 0x00451A30 at 0x007A3DE2), so (1, 0, 0) where the point is the place. [`crate::game::party::follow::jump_spot`] answers
/// this for a placeable.
pub fn jump_point_of_placeable(world: &World, target: u32) -> Option<(Vec3, Vec3)> {
    let t = world.get(target).filter(|t| t.kind == ObjectType::Placeable)?;
    // `GetNearestPointInList` (0x0074F650 at 0x007A3DC0) from the placeable's own place (+0x120, 0x007A3DAF).
    let spot = nearest_use_point(t.position, &t.creature.use_points, t.position);
    Some((spot, (t.position - spot).normalized()))
}

/// `CCPlaceable::UpdateAILevel` (slot 0x154, 0x0074D840) run for a placeable, from `CCObject::SetLocation` (0x00697042): the level
/// [`chosen_ai_level`] gives (the placeable active, alive and in the controlled creature's area: the player must exist,
/// 0x0074D87E) goes to `ForScript_SetAILevel` (0x0064B480, `CALL` at 0x0074D8AE), which honours the lock (+0x2B4). A placeable holds level 0
/// from its making (`CCPlaceable::InitFields`, `SetAILevel(this, 0)` at 0x0074EF7A). Not a placeable: nothing.
pub fn update_ai_level(world: &mut World, o: u32) {
    let Some(p) = world.get(o).filter(|p| p.kind == ObjectType::Placeable) else {
        return;
    };
    let controlled = crate::game::party::selection::controlled(world);
    let in_controlled_area = world.get(controlled).is_some_and(|c| c.area == p.area);
    let level = chosen_ai_level(p.active, world.is_dead(o), in_controlled_area);
    if let Some(p) = world.get_mut(o) {
        p.state.entry("ai_level").or_insert(INITIAL_AI_LEVEL);
    }
    crate::ai::ai_level::for_script_set_ai_level(world, o, level);
}

/// The level a placeable is made at (`CCPlaceable::InitFields`, `SetAILevel(this, 0)`, the push of 0 at 0x0074EF7A).
const INITIAL_AI_LEVEL: i32 = 0;

/// The level [`update_ai_level`] chooses: a placeable that exists (`GetPlaceableById` of its own id gives itself) and is active
/// (`active`: the +0x70 subobject's slot 0x6C, `CALL EDX` at 0x0074D868, `CCObject::IsActive` 0x00699FA0, vtable 0x00B1BF5C) is at level 0, or 1 if it is alive
/// (`ForScript_IsDead` 0) and in the area the controlled creature is in (+0x254 against `GetControlledCreatureAreaId`); any
/// other is -1 (`ForScript_SetAILevel` takes it).
pub fn chosen_ai_level(active: bool, dead: bool, in_controlled_area: bool) -> i32 {
    match (active, !dead && in_controlled_area) {
        (false, _) => -1,
        (true, false) => 0,
        (true, true) => 1,
    }
}

/// `CCPlaceable::SetIsBodyBag` (0x0074BD70): the visibility target and then the state at once, hidden for a flag and shown
/// without (0x0074BD7E, 0x0074BD87, and 0x0074BD99, 0x0074BDA2; `SetVisibilityImmediate` 0x00695C20 is the second call), then the flag kept (+0x600). The visibility lock (+0x1C8) that
/// would stop them is never 1 (`set_visibility_target`).
pub fn set_is_body_bag(world: &mut World, o: u32, flag: i32) {
    if world.get(o).is_none_or(|p| p.kind != ObjectType::Placeable) {
        return;
    }
    crate::world::objects::scene::set_visibility_target(world, o, flag == 0);
    // 0x00695C34: SetVisibilityImmediate stores the shown state and its target alpha at once.
    crate::world::objects::scene::set_visibility_immediate(world, o, flag == 0);
    if let Some(p) = world.get_mut(o) {
        p.state.insert(IS_BODY_BAG, flag);
    }
}

/// `CCPlaceable::ForScript_SetLocName` (0x0074CFC0, the placeable's vtable slot 0x130): the placeable's name takes the
/// LocString given whole, its text (`strings["name"]`, the wstring at +8, `std::wstring::operator=` 0x004C2AB0) and its
/// strref (`state["name_strref"]`, the dword at +4), each replaced or cleared as the given one has it or not. The exe writes
/// it twice, to the name attribute (+0xD4, its slot +0x54 at 0x0074CFD9) and to the placeable's own copy (+0x454's +0xC,
/// 0x0074CFEA..0x0074D011), whose notify (slot +0x24, `Stub::ReturnThis` 0x0079AF30) does nothing: one name here.
pub fn for_script_set_loc_name(world: &mut World, o: u32, text: Option<String>, strref: Option<i32>) {
    let Some(p) = world.get_mut(o) else { return };
    match text {
        Some(text) => p.strings.insert("name", text),
        None => p.strings.remove("name"),
    };
    match strref {
        Some(strref) => p.state.insert("name_strref", strref),
        None => p.state.remove("name_strref"),
    };
}

/// `CCPlaceable::GetModelTopHeight` (0x0074CC80, stored at +0x6C8 as the model loads): how far above its place a placeable's model
/// reaches. The `placeable_types` float (hash 0x0DD1F4C1) if the host has the model and the row gives a non-zero one; else the
/// highest z of the model's bounding box corners minus the placeable's z (+0x128); 0 with no model or no box.
///
/// `corner_z` is the z of each of the eight corners `GetWorldBoundingBoxCorners` (0x00543010) gives, in its order. The
/// highest starts at the first corner and a later one replaces it only where it is greater (0x0074CD59-0x0074CE07), so a
/// first corner that is not a number stays.
///
/// Left: [`super::get_height`] gives no box. The corners are the model object's cached box (+0x13C to +0x154) placed by its
/// transform, and the code does not settle what the cache holds when `OnModelReady` (0x00751FB0) and `FinishLoad`
/// (0x007528D0) call this: the constructor's flat box (0x0054FB5F, z 0 to 0, so 0 for an upright placeable, as no box
/// gives here) until `Object::GetBounds` (0x00549B80, its only writer, 0x00549C0C) has run for the model, the mesh's
/// real box after.
pub fn model_top_height(table: Option<f32>, corner_z: Option<[f32; 8]>, z: f32) -> f32 {
    match (table, corner_z) {
        (Some(t), _) if t != 0.0 => t,
        (_, Some(zs)) => zs[1..].iter().fold(zs[0], |top, &c| if top < c { c } else { top }) - z,
        _ => 0.0,
    }
}

/// `CCPlaceable::Covers` (0x0074DC40): whether a point is over a placeable's walk patch for its current state. The patch's rectangle
/// is its four corner cells (`corners`, each as `Pathfinding::Grid::CellPosition` 0x00A49B70 gives it in the patch's own frame: the
/// grid's origin (+0, +4) plus the index times the cell size (+0x30) plus the offset +0x38; the calls' (row, column) are (0, 0),
/// (0, columns - 1), (rows - 1, columns - 1) and (rows - 1, 0), columns +0x20 and rows +0x24, so in x and y the corners run (0, 0),
/// (max, 0), (max, max), (0, max)) grown by half a cell (+0x30 * 0.5) outward, turned by `Quaternion::FromTo` (0x004EDF80, at
/// 0x0074DE48) of +y onto the placeable's orientation vector (+0x130) as it is, in 3-D (`Quaternion::RotateVector` 0x004CB6D0), and
/// moved to the placeable's place, then tested as a polygon in x and y (`Geometry::PointInPolygon2D`). So a placeable faced along
/// a never-set (0, 0, 0) vector is turned as one faced along +x (FromTo's [`Vec3::normalized_or_x_axis`]), and a tilted one's patch
/// is narrowed by the tilt.
///
/// Left: the corners' height. `CellPosition` gives each corner its cell's height (`Grid::CellHeight` 0x00A492D0 at 0x00A49BC9), 0
/// for a grid with no heights (0x00A492DD); the exe reads a patch with the area grid's own loader (`CCPlaceable::LoadWalkPatches`
/// 0x007500E0 -> `AreaGridEntry::AreaGridEntry` 0x00A48D90), so a `.pwk` that held heights would give them. The corners are
/// taken at 0 here: the host's reader hands over no heights ([`crate::ai::pathfinding::placeable_patch::WalkPatch`] holds none), and a
/// height reaches x and y only through a tilted orientation, a turn about z leaving them as they are.
pub fn patch_covers(corners: &[Vec2; 4], cell: f32, orientation: Vec3, at: Vec2, point: Vec2) -> bool {
    let h = cell * 0.5;
    let grow = [[-h, -h], [h, -h], [h, h], [-h, h]];
    let turn = crate::math::Quat::from_to(Vec3::Y, orientation); // CALL 0x004EDF80 at 0x0074DE48
    let poly: Vec<Vec2> = (0..4)
        .map(|i| {
            let corner = Vec3::new(corners[i].x + grow[i][0], corners[i].y + grow[i][1], 0.0);
            turn.rotate(corner).xy() + at // CALL 0x004CB6D0, then ADDPS of +0x120
        })
        .collect();
    // 0x0074DF66: `Geometry::PointInPolygon2D` (0x004EB100).
    crate::world::interact::point_in_polygon_2d(point, &poly)
}

/// `CCPlaceable::Covers` (0x0074DC40): whether a point is over a placeable's walk patch for its current state ([`patch_covers`]),
/// the patch the host's for the placeable's appearance and state ([`crate::world::game::Data::walk_patch`]). Nothing is covered where there
/// is no patch for the state (0x0074DC84, 0x0074DC97, 0x0074DCA1) or it has no rows or no columns (0x0074DCAB, 0x0074DCB5).
/// The corners are the patch's cells (0, 0), (0, columns - 1), (rows - 1, columns - 1) and (rows - 1, 0) by
/// `Pathfinding::Grid::CellPosition` (0x00A49B70: the index times the cell plus the padding plus the base, on the x87 stack,
/// rounded once to a float); the place (+0x120) and facing (+0x130) are the placeable's own.
pub fn covers(data: Option<&dyn Data>, placeable: &crate::world::state::object::Object, point: Vec2) -> bool {
    let state = state_of(placeable);
    let Some(patch) = data.and_then(|d| d.walk_patch(placeable.appearance, state)) else {
        return false;
    };
    if patch.rows == 0 || patch.columns == 0 {
        return false;
    }
    let at =
        |i: i32, base: f32| (f64::from(i) * f64::from(patch.cell) + f64::from(patch.padding) + f64::from(base)) as f32;
    let cell = |row: i32, column: i32| Vec2::new(at(column, patch.base.x), at(row, patch.base.y));
    let (last_row, last_column) = (patch.rows - 1, patch.columns - 1);
    let corners = [
        cell(0, 0),
        cell(0, last_column),
        cell(last_row, last_column),
        cell(last_row, 0),
    ];
    patch_covers(
        &corners,
        patch.cell,
        placeable.orientation,
        placeable.position.xy(),
        point,
    )
}

/// A placeable's shapes in the scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shapes {
    /// Out of the scene: an inactive placeable (seen in vanilla, #242; how is inferred).
    Off,
    /// Each shape with its own `.phy` mask: any placeable but a door, in every state.
    Own,
    /// A door's: `CCPlaceable::SetCollisionBlocking` (0x0074D350, from 0x0074E850 for BaseType 1 alone) keeps the
    /// shapes and writes one groups mask over all of them (PhysicsObject slot 0x58 -> `PhysicsActor::SetGroupsMask`
    /// 0x0081E5F0, {mask, 0, 0, 0} on every shape): its physics object's groups mask as made (+0x6D8,
    /// `PhysicsObject::GetGroupsMask` 0x00839080) while its state blocks
    /// (`DoorBlocks` 0x0074BCC0), else 1, Items. So an open door's shapes leave the walkers' (0x02011134), sight's
    /// (0x24) and the arrows' (0x1024) masks and stay in the cursor's (the host's `CURSOR_MASK`): its leaf is still clicked.
    Door { blocks: bool },
    /// A dead placeable, no door, of a type removed when dead: `CCPlaceable::SetCurrentHealth` (0x0074E8E0) calls
    /// `SetCollisionBlocking(0)` (at 0x0074E92A) and so writes [`DOOR_OPEN_MASK`] over every shape
    /// ([`set_collision_blocking`] with `blocks` clear): out of the walkers', sight's and the arrows' masks, still clicked.
    /// Nothing writes another mask over such a placeable's shapes after (`UpdateDoorCollision` 0x0074E850, the only other
    /// caller of 0x0074D350, is a door's alone).
    Dead,
}

/// The groups mask `CCPlaceable::SetCollisionBlocking` (0x0074D350, `MOV ECX, 0x1` at 0x0074D39A) writes over a door's
/// shapes while its state does not block: Items alone.
pub const DOOR_OPEN_MASK: u32 = 0x1;

/// `CCPlaceable::SetCollisionBlocking` (0x0074D350): the groups mask written over every shape of a door's physics object
/// (slot 0x58 -> `PhysicsActor::SetGroupsMask` 0x0081E5F0): `own_mask`, the object's groups mask as made (+0x6D8,
/// `PhysicsObject::GetGroupsMask` 0x00839080), while `blocks`, else [`DOOR_OPEN_MASK`]. A placeable with no physics object
/// has nothing written (0x0074D379); the host's is a prop with no shapes.
pub fn set_collision_blocking(blocks: bool, own_mask: u32) -> u32 {
    if blocks { own_mask } else { DOOR_OPEN_MASK }
}

/// A placeable's shapes in the scene by its activity, whether it is a door and whether a door's state blocks.
pub fn shapes_of(active: bool, door: bool, door_blocks: bool) -> Shapes {
    match (active, door) {
        (false, _) => Shapes::Off,
        (true, false) => Shapes::Own,
        (true, true) => Shapes::Door { blocks: door_blocks },
    }
}

/// A placeable's shapes in the scene ([`shapes_of`] by its active byte), with the collision side of
/// `CCPlaceable::SetCurrentHealth` (0x0074E8E0): at health below 1 a type removed when dead (`IsRemovedWhenDead` 0x0074D1B0,
/// `removed_when_dead`) has `SetCollisionBlocking(0)` (0x0074E92A), so its shapes take Items alone ([`Shapes::Dead`]). As the
/// walk patch's ([`crate::world::doors::patch_lost_dead`]), the state's health stands for the call. An inactive placeable's
/// shapes are out of the scene all the same.
///
/// Left: a door (BaseType 1) keeps its state's shapes. The call makes no base-type test, but a door's mask is written again
/// by `UpdateDoorCollision` (0x0074E850: `SetCollisionBlocking(DoorBlocks())`) at its next state change
/// (`ForScript_SetPlaceableState` 0x0074F9D0), at `AddToScene` (0x0074F7A0) and at `ShowRoofsForScene` (0x006403F0), so
/// which mask a dead door has is the order of those calls, which the health alone does not give; and no door type is
/// removed when dead (DAOLib dev/PLACEABLES.md: every `StateCnt_Door` type has `RemoveWhenDead` 0).
pub fn placeable_shapes(
    o: &crate::world::state::object::Object,
    door: bool,
    door_blocks: bool,
    removed_when_dead: impl FnOnce() -> bool,
) -> Shapes {
    match shapes_of(o.active, door, door_blocks) {
        Shapes::Own if crate::world::doors::patch_lost_dead(o, removed_when_dead) => Shapes::Dead,
        shapes => shapes,
    }
}
