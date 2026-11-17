//! A placeable's state controller: its row for a state, the state set, and a dead placeable removed by its type.

use super::{PLACEABLE_STATE, PLACEABLE_STATE_BEFORE, PLACEABLE_TRANSITION};
use crate::math::Mat4;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    /// An object's state by key, or its default.
    /// A placeable's state controller row for a state (its current one by default): none where
    /// the data tables or its appearance's controller are not at hand.
    pub(crate) fn placeable_row(&self, o: u32, state: Option<i32>) -> Option<[i32; 7]> {
        row_of(self.world, self.data, o, state)
    }

    /// SetPlaceableState (0x0074F9D0, lib-agent-2's reading): the state stored, the one it left kept
    /// for the host (which plays the controller's transition [old][new], then the idle [new][new],
    /// and swaps the walk-grid patch); a state that offers no action makes the placeable not
    /// interactive (SetObjectInteractive(0), 0x0069BA70: still drawn, no longer usable), as a dead
    /// door is. A dead placeable whose type is removed when dead goes (#296) when its animation ends:
    /// [`placeable_animation_done`].
    pub(crate) fn set_placeable_state(&mut self, o: u32, state: i32) {
        self.for_script_set_placeable_state(o, state, false);
    }

    /// `CCPlaceable::ForScript_SetPlaceableState` (0x0074F9D0) with its instant flag: [`Functions::set_placeable_state`] is the
    /// flag clear, as every script command passes it. Set (`OnModelReady` 0x00751FB0 passes 1 at 0x00752071), the state is
    /// applied even where it is the one stored (0x0074F9F2), no transition is played and the transition byte is left (the
    /// state's own idle is played at once, 0x0074FA8D, the host's first look); a placeable dead (+0x66C at or below 0,
    /// 0x0074FAB2) whose type is removed when dead is destroyed with no delay (slot 0x198 given 0, 0x0074FACE). Both then clamp
    /// and store the state, make a state that offers no action not interactive and refresh the action labels.
    pub(crate) fn for_script_set_placeable_state(&mut self, o: u32, state: i32, instant: bool) {
        let Some(appearance) = self.world.get(o).map(|p| p.appearance) else {
            return;
        };
        // A placeable with no state controller (+0x654 null) does nothing at all (0x0074F9D0 returns at once); where the host has
        // no tables the state is stored as asked.
        let count = match self.data {
            Some(data) => match data.placeable_state_count(appearance) {
                Some(count) => count,
                None => return,
            },
            None => i32::MAX,
        };
        let Some(p) = self.world.get_mut(o) else { return };
        // The same state asked again, with the instant flag no script passes clear, does nothing at all
        // (`ForScript_SetPlaceableState` 0x0074F9D0 tests the stored state against the new one first).
        let old = p.state.get(PLACEABLE_STATE).copied().unwrap_or(0);
        if old == state && !instant {
            return;
        }
        if !instant {
            // The transition animation [old][new]: when it does not loop the transition byte is set (0x0074FA4D), when it loops
            // and the byte is set it is cleared (0x0074FA5B).
            let transition = self
                .data
                .and_then(|d| d.placeable_transition(appearance, old, state).map(|t| (d, t)))
                .map(|(d, t)| crate::animation::is_animation_looping(d, t.animation, t.tree_loops));
            let Some(p) = self.world.get_mut(o) else { return };
            match transition {
                Some(false) => _ = p.state.insert(PLACEABLE_TRANSITION, 1),
                Some(true) => _ = p.state.remove(PLACEABLE_TRANSITION),
                None => {}
            }
        } else if crate::world::properties::health_of(self.world, o) <= 0 && removed_when_dead(self.data, appearance) {
            // 0x0074FAB2 `CMP [ESI+0x66C], 0; JG`, `IsRemovedWhenDead` 0x0074D1B0, then slot 0x198 (`ForScript_DestroyObject`
            // 0x00696A60) with a delay of 0.
            let now = self.world.now;
            crate::world::destroy::queue(self.world, o, now);
        }
        // The stored state is 0 where the asked one is past the table's count (0x0074FAEA `CMP [table + 0x20]`, `SBB`, `AND`).
        let state = if state >= count { 0 } else { state };
        let row = row_of(self.world, self.data, o, Some(state));
        let Some(p) = self.world.get_mut(o) else { return };
        p.state.insert(PLACEABLE_STATE, state);
        p.state.insert(PLACEABLE_STATE_BEFORE, old);
        if row.is_some_and(|r| r[0] == 0 && r[3] == 0) {
            self.set_object_interactive(o, false); // CCObject::SetObjectInteractive(0) 0x0069BA70
        }
        // The state's end: `RefreshActionLabels(true)` (0x0074FBAA).
        self.refresh_action_labels(o, true);
    }

    /// `CCPlaceable::SnapToCurrentState` (0x0074FBC0): the stored state (+0x658) applied again with the instant flag
    /// (`PUSH 0x1` at 0x0074FBC7, [`Functions::for_script_set_placeable_state`]), as `Conversation::ReleaseLookAt`
    /// (0x007F2800) does for a placeable a scene lets go: no transition, the state's own idle at once, a dead one of a type
    /// removed when dead destroyed, a state with no action not interactive, the labels made again.
    pub(crate) fn snap_to_current_state(&mut self, o: u32) {
        let Some(state) = self
            .world
            .get(o)
            .map(|p| p.state.get(PLACEABLE_STATE).copied().unwrap_or(0))
        else {
            return;
        };
        self.for_script_set_placeable_state(o, state, true);
    }

    /// `CCPlaceable::RefreshActionLabels` (0x0074C760): the two texts the pointer shows for the actions its state offers
    /// (`GetAction` 0 and 1), kept in the placeable's strings as `action_label` and `action_label_2`. Each is the
    /// text of its row of placeable_interactions (table 100): the `StrRef` (the `DisabledStrRef` for the first when
    /// `enabled` is clear) when that is set, else "?" and the row's `Label` (`DisabledLabel` likewise); an action of 0
    /// leaves its label empty. The second always reads the enabled columns. Nothing happens without the rules.
    pub fn refresh_action_labels(&mut self, o: u32, enabled: bool) {
        let Some(data) = self.data else { return };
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
            placeable_action(self.world, self.data, o, 0),
            placeable_action(self.world, self.data, o, 1),
        );
        let (s0, l0) = if enabled {
            ("StrRef", "Label")
        } else {
            ("DisabledStrRef", "DisabledLabel")
        };
        let texts = (label(first, s0, l0), label(second, "StrRef", "Label"));
        if let Some(p) = self.world.get_mut(o) {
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
    /// leaves such a placeable inactive, then the walk patch, the host's) and the top height stored (+0x6C8,
    /// `GetModelTopHeight` 0x0074CC80, which [`super::get_height`] answers from the model's being made). The model-ready byte
    /// +0x6D4 it sets is read by nothing but the copy (0x007525A4).
    pub fn on_model_ready(&mut self, o: u32, failed: bool) {
        if failed {
            return;
        }
        let Some(state) = self
            .world
            .get(o)
            .map(|p| p.state.get(PLACEABLE_STATE).copied().unwrap_or(0))
        else {
            return;
        };
        // 0x00752071 `PUSH 0x1`: instant.
        self.for_script_set_placeable_state(o, state, true);
        self.collect_node_points(o); // 0x0075207D
        if let Some(active) = self.world.get(o).map(|p| p.is_active()) {
            // 0x00752096: the whole `SetActive`, not the byte alone.
            self.set_active(o, active);
        }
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
        let Some(appearance) = self.world.get(o).map(|p| p.appearance) else {
            return;
        };
        let nodes = self.data.map(|d| d.use_points(appearance)).unwrap_or_default();
        let Some(p) = self.world.get_mut(o) else { return };
        let placed = Mat4::from_quaternion_translation(p.rotation, p.position);
        p.creature.use_points.extend(
            nodes
                .into_iter()
                .map(|Vec3 { x, y, z }| node_point(placed.multiply_vector4([x, y, z, 1.0]))),
        );
    }

    pub(crate) fn state_of(&self, o: u32, key: &str, default: i32) -> i32 {
        self.world
            .get(o)
            .and_then(|o| o.state.get(key))
            .copied()
            .unwrap_or(default)
    }
}

/// The "no result" a state controller row answers (0xFFFF, `MOV EAX, 0xffff` at 0x00A3BB16): a table's -1 read as its
/// 16 bits, which `ForScript_SetPlaceableActionResult` tests (`CMP AX, 0xffff` at 0x0074FC40).
const NO_ACTION_RESULT: u16 = 0xFFFF;

/// `PlaceableStateTable::GetActionResult` (0x00A3BB10): the state a placeable's controller row gives `action`. The row's
/// Action0 then Action1 are tried (the loop at 0x00A3BB40, two entries 6 bytes apart), each a 16-bit entry compared
/// with the whole action (`MOVZX EBX, word ptr [EDX]` / `CMP EBX, EDI`): an action of 0 (0x00A3BB29), negative or above
/// 0xFFFF matches none. The first match gives its Success (0x00A3BB63), or its Success-a with the variation
/// (0x00A3BB70), as 16 bits; none for no match or a result of 0xFFFF. The state's range (0x00A3BB1B..0x00A3BB20) is
/// the row's own lookup, which finds no row outside the table.
pub(crate) fn get_action_result(row: [i32; 7], action: i32, variation: bool) -> Option<i32> {
    let entry = |at: usize| u32::from(row[at] as u16);
    let n = [0, 3].into_iter().find(|&n| action != 0 && entry(n) == action as u32)?;
    let result = row[if variation { n + 2 } else { n + 1 }] as u16;
    (result != NO_ACTION_RESULT).then_some(i32::from(result))
}

fn row_of(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    o: u32,
    state: Option<i32>,
) -> Option<[i32; 7]> {
    let p = world.get(o)?;
    let state = state.unwrap_or_else(|| p.state.get(PLACEABLE_STATE).copied().unwrap_or(0));
    data?.placeable_state(p.appearance, state)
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
    world: &mut crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    creature: u32,
    placeable: u32,
    action: i32,
) -> bool {
    let enabled = placeable_action_enabled(world, creature, placeable, action);
    // Every path ends in `RefreshActionLabels(placeable, enabled)` (0x006A88E2).
    let mut f = Functions::new(world);
    f.data = data;
    f.refresh_action_labels(placeable, enabled);
    enabled
}

fn placeable_action_enabled(world: &crate::world::World, creature: u32, placeable: u32, action: i32) -> bool {
    // The primary action is asked of slot 0x100 with 0 (0x006A8875), whatever key is held: the caller (0x0070CDA0) asks this only
    // when the secondary key is up.
    if action != ACTION_UNLOCK {
        return true;
    }
    let (Some(p), Some(c)) = (world.get(placeable), world.get(creature)) else {
        return false;
    };
    let state = |k: &str| p.state.get(k).copied().unwrap_or(0);
    if state("key_required") == 0 && state("pick_lock_level") < PICK_LOCK_LIMIT && c.abilities.contains(&HIDDEN_ROGUE) {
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
/// `CCPlaceable::GetAction` (vtable +0x100, 0x0074C720, ID 17858): the action its current state offers, `index` 0 the row's
/// Action0 and 1 its Action1 (`PlaceableStateTable::GetAction` 0x00A3BAE0), 0 with no state controller. The exe also answers
/// 0 for an action of 4 (Destroy), of either index, while the object's Plot byte (+0x2C4, `IsPlot` 0x00659B10's, the state
/// "plot": the template's Plot or SetPlot) is set (0x0074C744..0x0074C753): a plot placeable can't be destroyed by a click.
pub(crate) fn placeable_action(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    o: u32,
    index: usize,
) -> i32 {
    // The row's Action0 or Action1 (`Data::placeable_state`'s order: Action0, Success0, Success0a, Action1, ...).
    let action = row_of(world, data, o, None).map_or(
        0,
        |[action0, _, _, action1, ..]| {
            if index == 0 { action0 } else { action1 }
        },
    );
    action_unless_plot(world.get(o), action)
}

/// `CCPlaceable::GetAction`'s plot test (0x0074C744): a Destroy (4) is no action for a plot object. The disassembly:
/// `0074c744 CMP AX,0x4 / JNZ 0x0074c756 / CMP byte ptr [ESI+0x2c4],0x0 / JZ 0x0074c756 / XOR AX,AX`.
pub fn action_unless_plot(o: Option<&crate::world::state::object::Object>, action: i32) -> i32 {
    let plot = o.is_some_and(|o| o.state.get("plot").copied().unwrap_or(0) != 0);
    // 0x0074C720: `0074c744 CMP AX,0x4 / JNZ 0x0074c756`.
    if action == 4 && plot { 0 } else { action }
}

/// `placeable_types.RemoveWhenDead` (hash 0x1DEAA1EA, read by `CCPlaceable` 0x0074D1B0, ID 17872) for a placeable's
/// appearance: such a type is destroyed once it is dead.
pub(crate) fn removed_when_dead(data: Option<&dyn crate::world::game::Data>, appearance: i32) -> bool {
    data.and_then(|d| d.m2da_int(93, "RemoveWhenDead", appearance, ""))
        .unwrap_or(0)
        != 0
}

/// The sound a placeable plays when its container panel opens (`CCPlaceable::PlayOpenContainerSound` 0x0074C2B0, which
/// `GUIInventory::OnShow` 0x00731280 calls on the panel's container): placeable_types' (table 93) `OpenContainerSound` (hash
/// 0x98094859) at the placeable's appearance row (+0x4F0), when the cell is set. The exe starts it with
/// `ForScript_PlaySound` (0x005BC7F0) with no position, no loop and no parameters: a plain 2D event by name.
pub(crate) fn open_container_sound(data: Option<&dyn crate::world::game::Data>, appearance: i32) -> Option<String> {
    data?
        .m2da_string(93, "OpenContainerSound", appearance, "")
        .filter(|s| !s.is_empty())
}

/// When a dead placeable of a type removed when dead goes (#296; DAOLib dev/PLACEABLES.md, "A dead placeable is removed only by
/// its type"): `CCPlaceable::OnAnimEventAnimationDone` (vtable slot 51, 0x0074D200, ID 17873), the handler of the end of
/// the placeable's animation, clears its transition byte (+0x6CC) and, with its health (+0x66C) at or below 0 and a type
/// that is removed when dead (0x0074D1B0), fades it (`SetVisibilityTarget(0)`, [`crate::world::objects::scene::set_visibility_target`]) and destroys it 3000 ms on
/// (slot +0x198, `CCObject::ForScript_DestroyObject` 0x00696A60). So the 3 s run from the end of the state's transition
/// animation (a door's closing, a chest's opening), not from `SetPlaceableState` (0x0074F9D0), whose only own destroy is its
/// instant flag's (0x0074FAB2), which no script command passes. The host calls this where the placeable's animation
/// ends; the destroy then comes due as any other ([`crate::world::destroy`]).
pub fn placeable_animation_done(world: &mut crate::world::World, data: Option<&dyn crate::world::game::Data>, o: u32) {
    let Some(p) = world.get(o).filter(|p| p.kind == ObjectType::Placeable) else {
        return;
    };
    // The transition byte (+0x6CC) is cleared first (0x0074D200).
    let appearance = p.appearance;
    if let Some(p) = world.get_mut(o) {
        p.state.remove(PLACEABLE_TRANSITION);
    }
    if crate::world::properties::health_of(world, o) <= 0 && removed_when_dead(data, appearance) {
        // The fade out the 3 s run under (`SetVisibilityTarget(0)`, 0x00695C00), done on every animation-done (0x0074D227).
        crate::world::objects::scene::set_visibility_target(world, o, false);
        // Slot 0x198 with 3000 (`CCObject::ForScript_DestroyObject` 0x00696A60): with a destroy already pending it does nothing,
        // so the first delay wins (as the script command's, `functions.rs`), and the fade alone is done again.
        let at = world.now + 3.0;
        crate::world::destroy::queue(world, o, at);
    }
}

/// `GdaTables::AnimTypeHasFlag` (0x005CA610): true where the animation row is not 0 and the Animations table's `Type` column
/// (worksheet 0, `CRules::GetInt(0, row, 0x12A02374)`) has a bit of the mask; `CCObject::IsAnimationLooping` (0x00695390) asks
/// it with mask 1 of an object with no animation base.
pub(crate) fn anim_type_has_flag(data: &dyn crate::world::game::Data, row: i32, mask: i32) -> bool {
    row != 0 && data.m2da_int(0, "Type", row, "").is_some_and(|t| t & mask != 0)
}

/// `CCPlaceable::IsPickable` (slot 0x190, 0x00750ED0): the interactive byte (+0x42C) with its rooms' state (+0x6E4) in view
/// ([`crate::world::rooms::placeable_room_in_view`]), which the pick asks of a placeable before slot 0x194 ([`is_usable_now`]). An
/// absent interactive flag reads as interactive.
pub fn is_pickable(o: &crate::world::state::object::Object) -> bool {
    o.state.get("interactive").copied().unwrap_or(1) != 0 && crate::world::rooms::placeable_room_in_view(o)
}

/// `CCPlaceable::IsUsableNow` (slot 0x194, 0x00750F90): the interactive byte (+0x42C) with the transition byte (+0x6CC) clear, which
/// the pick asks of a placeable that passed its view test (slot 0x190). An absent interactive flag reads as interactive.
pub fn is_usable_now(o: &crate::world::state::object::Object) -> bool {
    o.state.get(PLACEABLE_TRANSITION).copied().unwrap_or(0) == 0
        && o.state.get("interactive").copied().unwrap_or(1) != 0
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
    put("rank", int("Rank"));
    put("treasure_category", int("TreasureCategory"));
    state
}

/// A placeable's saved body-bag flag (+0x600, `SetIsBodyBag` 0x0074BD70; SaveToStruct 0x0074D600 writes it as field 0x40D9, non-zero as 1).
pub const IS_BODY_BAG: &str = "is_body_bag";
/// The angle a placeable is turning to (+0x6DC, `SetFacingAngle` 0x0074BB10), as the bits of the f32 (the state keeps ints).
const TURN_TARGET: &str = "turn_target_bits";
/// Whether it is turning (+0x6E0).
const TURNING: &str = "turning";
impl Functions<'_> {
    /// Part of `CCPlaceable::SetCurrentHealth`: `CCPlaceable::SetCurrentHealth` (0x0074E8E0, slot 73): at health below 1 a placeable with no items is made not interactive
    /// (`SetObjectInteractive(0)`), and one whose type is removed when dead (`IsRemovedWhenDead` 0x0074D1B0) has its walk patch taken
    /// out and its collision off, which the host reads from the health ([`crate::world::doors::patch_lost_dead`],
    /// [`placeable_shapes`]); then the health is
    /// stored. Anything not a placeable keeps the plain value.
    ///
    /// The health is stored last (0x0074E92F), so `ApplyWalkPatch` (0x0074DBA0) tests the health before the call
    /// (0x0074DBC3): a placeable already dead has no patch to take out, one alive loses it. Either way a dead one of a
    /// removed type has none after, which is what the host reads.
    pub(super) fn set_placeable_current_health(&mut self, o: u32, health: i32) {
        let Some(p) = self.world.get(o) else { return };
        if p.kind == ObjectType::Placeable && health < 1 && is_inventory_empty(p) {
            self.set_object_interactive(o, false); // CCObject::SetObjectInteractive(0) 0x0069BA70
        }
        if let Some(p) = self.world.get_mut(o) {
            p.state.insert("health", health);
        }
    }

    /// Part of `CCPlaceable::OnItemAdded`: `CCPlaceable::OnItemAdded` (0x0074BE00): after `ItemPossessor::OnItemAdded` (0x00763390: the item's holder noted, INVENTORY_ADDED
    /// raised, both the caller's `inventory_event`) the placeable is made interactive again (`CCObject::SetObjectInteractive(1)`
    /// 0x0069BA70: the byte, then its marker by its slot 0x94), so a container that went quiet empty answers to a use once
    /// it holds something, and shows the marker where its state offers the opening. Nothing for any other possessor.
    pub(crate) fn placeable_on_item_added(&mut self, to: u32) {
        if self.world.get(to).is_some_and(|p| p.kind == ObjectType::Placeable) {
            self.set_object_interactive(to, true);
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
    /// not flown ([`crate::game::effects::projectiles::fly_projectiles`]), until a launch pops the queue. Left to their own ports: the
    /// placeable's animation event that calls this (the host raises only a placeable's sound events) and its launch.
    pub fn placeable_on_anim_event_projectile_load(&mut self, o: u32) -> Option<u32> {
        let p = self.world.get(o)?;
        let (item, kind) = p.inventory.iter().find_map(|&item| {
            let row = self.base_column(item, "Projectile").unwrap_or(0);
            (row != 0).then_some((item, row))
        })?;
        let crust = self
            .world
            .get(item)
            .and_then(|i| i.locals.ints.get("ITEM_CRUST").copied())
            .unwrap_or(0);
        let base_item = self.item(item).map_or(0, |i| i.base_item);
        // Its own area (`GetArea`); the start takes the controlled creature's where that is none (`add_projectile`).
        let area = self
            .world
            .get(o)
            .map_or(crate::scripting::value::OBJECT_INVALID, |p| p.area);
        // The constructor's source: nothing here writes it; the start hangs the model on its owner's hold node
        // (`AttachToHoldNode` 0x007E6F70, the host's).
        let source = crate::game::effects::projectiles::CONSTRUCTED_SOURCE;
        let id = self.add_projectile(kind, area, source, |p| {
            p.owner = o;
            p.base_item = base_item;
            p.crust = crust;
        });
        if let Some(p) = self.world.get_mut(o) {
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
pub fn placeable_should_show_interactive_effect(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    o: u32,
) -> bool {
    let Some(p) = world.get(o).filter(|p| p.kind == ObjectType::Placeable) else {
        return false;
    };
    p.state.get("interactive").copied().unwrap_or(1) != 0
        && !is_inventory_empty(p)
        && matches!(placeable_action(world, data, o, 0), 3 | 0xB)
}

/// Part of `CCPlaceable::SetFacingAngle`: `CCPlaceable::SetFacingAngle` (0x0074BB10): the angle a placeable is to turn to (the engine's, degrees), turning begun; [`placeable_turn`]
/// does the turning each update.
pub fn placeable_set_facing_angle(world: &mut crate::world::World, o: u32, angle: f32) {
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
pub(crate) fn turn_rate(data: Option<&dyn crate::world::game::Data>, appearance: i32) -> f32 {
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
pub fn placeable_update_turn(
    world: &mut crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    o: u32,
    dt: f32,
) {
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
///   null at 0x0074D97F and 0x0074D99C): [`IN_VIEW`](crate::world::rooms::IN_VIEW) where either is in view, else
///   [`SEEN_BEFORE`](crate::world::rooms::SEEN_BEFORE) where either was seen before, else
///   [`NEVER_SEEN`](crate::world::rooms::NEVER_SEEN) (0x0074D9A4-0x0074D9C2).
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
    world: &mut crate::world::World,
    rooms: &crate::world::rooms::RoomVisibility,
    o: u32,
    door: bool,
    stands_in: Option<i32>,
) -> Option<f32> {
    use crate::world::rooms::{IN_VIEW, NEVER_SEEN, ROOM_1, ROOM_2, ROOM_SEEN_STATE, SEEN_BEFORE};
    let p = world.get(o).filter(|p| p.kind == ObjectType::Placeable)?;
    let in_area = world.get(p.area).is_some_and(|a| a.kind == ObjectType::Area);
    // The room +0x150 names, as the area is asked for it (0x0074D8F6): a door does not ask.
    let own_room = stands_in.filter(|_| in_area && !door);
    let state = if !in_area {
        NEVER_SEEN
    } else if door {
        // 0x0074D978 and 0x0074D995, each room's +0x100 (0x0074D981, 0x0074D99E).
        let [a, b] = [ROOM_1, ROOM_2].map(|k| match p.state.get(k).copied().unwrap_or(-1) {
            -1 => NEVER_SEEN,
            _ if !rooms.engaged => IN_VIEW, // INFERRED (see the doc)
            room => rooms.state.get(&room).copied().unwrap_or(NEVER_SEEN),
        });
        if a == IN_VIEW || b == IN_VIEW {
            IN_VIEW
        } else if a == SEEN_BEFORE || b == SEEN_BEFORE {
            SEEN_BEFORE
        } else {
            NEVER_SEEN
        }
    } else {
        // The room's +0x100 at 0x0074D95C; in view where the host keeps none for it, INFERRED (see the doc).
        own_room.map_or(NEVER_SEEN, |room| rooms.state_of(room).unwrap_or(IN_VIEW))
    };
    // 0x0074D905-0x0074D95A: the darkness of the room a +0x610 placeable stands in, given to its model on a change.
    let kept = room_darkness(p);
    let tint_alpha = own_room
        .and_then(|room| rooms.darkness_of_room(Some(room)))
        .filter(|d| !crate::world::area::within_tolerance(*d, kept, DARKNESS_TOLERANCE));
    // 0x0074D9D9-0x0074D9E9: +0x41C is the room `stands_in` names (`SetRoom` 0x00695D10 writes both together).
    let shown = state != NEVER_SEEN && (door || stands_in.is_some());
    crate::world::creature::room_visibility::set_shown_in_room(world, o, shown);
    if let Some(p) = world.get_mut(o) {
        if let Some(d) = tint_alpha {
            p.state.insert(ROOM_DARKNESS, d.to_bits() as i32); // 0x0074D944
        }
        p.state.insert(ROOM_SEEN_STATE, i32::from(state));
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
pub fn jump_point_of_placeable(world: &crate::world::World, target: u32) -> Option<(Vec3, Vec3)> {
    let t = world.get(target).filter(|t| t.kind == ObjectType::Placeable)?;
    // `GetNearestPointInList` (0x0074F650 at 0x007A3DC0) from the placeable's own place (+0x120, 0x007A3DAF).
    let spot = nearest_use_point(t.position, &t.creature.use_points, t.position);
    Some((spot, (t.position - spot).normalized()))
}

/// `CCPlaceable::UpdateAILevel` (slot 0x154, 0x0074D840) run for a placeable, from `CCObject::SetLocation` (0x00697042): the level
/// [`chosen_ai_level`] gives (the placeable active, alive and in the controlled creature's area: the player must exist,
/// 0x0074D87E) goes to `ForScript_SetAILevel` (0x0064B480, `CALL` at 0x0074D8AE), which honours the lock (+0x2B4). A placeable holds level 0
/// from its making (`CCPlaceable::InitFields`, `SetAILevel(this, 0)` at 0x0074EF7A). Not a placeable: nothing.
pub fn update_ai_level(world: &mut crate::world::World, o: u32) {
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
pub fn set_is_body_bag(world: &mut crate::world::World, o: u32, flag: i32) {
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
pub fn for_script_set_loc_name(world: &mut crate::world::World, o: u32, text: Option<String>, strref: Option<i32>) {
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
pub fn covers(
    data: Option<&dyn crate::world::game::Data>,
    placeable: &crate::world::state::object::Object,
    point: Vec2,
) -> bool {
    let state = placeable.state.get(PLACEABLE_STATE).copied().unwrap_or(0);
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

#[cfg(test)]
mod rules {
    use super::*;
    use crate::world::World;

    fn placeable(w: &mut World) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO)
    }

    /// `CCPlaceable::ForScript_SetLocName` (0x0074CFC0): the placeable's name text is the LocString's (+8, 0x0074CFFC).
    #[test]
    fn for_script_set_loc_name_0x0074cfc0_sets_the_text() {
        let mut w = World::default();
        let p = placeable(&mut w);
        for_script_set_loc_name(&mut w, p, Some("Corpse".into()), None);
        assert_eq!(
            w.get(p).unwrap().strings.get("name").map(String::as_str),
            Some("Corpse")
        );
    }

    /// 0x0074CFC0: the placeable's name strref is the LocString's (+4, 0x0074CFEF..0x0074CFF5).
    #[test]
    fn for_script_set_loc_name_0x0074cfc0_sets_the_strref() {
        let mut w = World::default();
        let p = placeable(&mut w);
        for_script_set_loc_name(&mut w, p, None, Some(1234));
        assert_eq!(w.get(p).unwrap().state.get("name_strref"), Some(&1234));
    }

    /// 0x0074CFC0: the name is replaced whole; what the given LocString lacks is gone, not kept from before.
    #[test]
    fn for_script_set_loc_name_0x0074cfc0_replaces_the_name_whole() {
        let mut w = World::default();
        let p = placeable(&mut w);
        for_script_set_loc_name(&mut w, p, Some("Old".into()), Some(7));
        for_script_set_loc_name(&mut w, p, None, Some(8));
        let o = w.get(p).unwrap();
        assert_eq!((o.strings.get("name"), o.state.get("name_strref")), (None, Some(&8)));
        for_script_set_loc_name(&mut w, p, Some("New".into()), None);
        let o = w.get(p).unwrap();
        assert_eq!(
            (o.strings.get("name").map(String::as_str), o.state.get("name_strref")),
            (Some("New"), None)
        );
    }

    /// `CCPlaceable::IsInventoryEmpty` (0x006A4500): an item location with no item is empty (a count of 0 gives 1 at
    /// 0x006A4512).
    #[test]
    fn is_inventory_empty_0x006a4500_is_true_with_no_item() {
        let mut w = World::default();
        let p = placeable(&mut w);
        assert!(is_inventory_empty(w.get(p).unwrap()));
    }

    /// `CCPlaceable::IsInventoryEmpty` (0x006A4500): any nonzero item count, one or several, is not empty.
    #[test]
    fn is_inventory_empty_0x006a4500_is_false_with_one_or_more_items() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let area = w.get(p).unwrap().area;
        for n in 1..=3 {
            let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
            w.get_mut(p).unwrap().inventory.push(item);
            assert!(!is_inventory_empty(w.get(p).unwrap()), "{n} items");
        }
    }

    /// An item of base 1, stack 1, with no ability (200000, the shipped items' none), held by no one.
    fn loose_item(w: &mut World) -> u32 {
        let id = w.add(
            ObjectType::Item,
            "i",
            "i",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let t = crate::game::items::ItemTemplate {
            base_item: 1,
            stack: 1,
            ability: -1,
            ..crate::game::items::ItemTemplate::default()
        };
        let mut data = crate::game::items::ItemData::of(&t);
        data.ability = 200_000;
        w.get_mut(id).unwrap().item = Some(data);
        id
    }

    /// `OnItemAdded` (0x0074BE00, `SetObjectInteractive(1)` at 0x0074BE26): an item put in a container emptied and killed
    /// (made not interactive by `SetCurrentHealth` 0x0074E8E0) makes it interactive again.
    #[test]
    fn on_item_added_0x0074be00_makes_a_quiet_container_interactive() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let item = loose_item(&mut w);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 0);
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 0);
        assert!(f.add_item(item, p));
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 1);
    }

    /// `OnItemAdded` (0x0074BE00): `ItemPossessor::OnItemAdded` (0x00763390, at 0x0074BE08) runs first: the placeable holds the
    /// item and INVENTORY_ADDED is raised to it for the item; the placeable is interactive after.
    #[test]
    fn on_item_added_0x0074be00_runs_the_possessors_add_first() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let item = loose_item(&mut w);
        w.get_mut(p).unwrap().state.insert("interactive", 0);
        let mut f = Functions::new(&mut w);
        assert!(f.add_item(item, p));
        assert!(f.world.get(p).unwrap().inventory.contains(&item));
        let mut added = 0;
        while let Some((to, q)) = f.world.next_due_to() {
            if q.event.kind == crate::game::items::EVENT_INVENTORY_ADDED && to == p && q.event.objects.contains(&item) {
                added += 1;
            }
        }
        assert_eq!(added, 1);
        assert!(crate::world::interact::interactive(w.get(p).unwrap()));
    }

    /// `OnItemAdded` (0x0074BE00): a placeable already interactive stays so (`SetObjectInteractive(1)` writes 1 whatever it held).
    #[test]
    fn on_item_added_0x0074be00_keeps_an_interactive_placeable_interactive() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let item = loose_item(&mut w);
        let mut f = Functions::new(&mut w);
        assert!(f.add_item(item, p));
        assert!(crate::world::interact::interactive(w.get(p).unwrap()));
    }

    /// A container emptied and killed goes quiet, and answers to a use again once something is put in it (0x0074E8E0, 0x0074BE00).
    #[test]
    fn an_empty_dead_container_is_not_interactive_until_it_holds_something() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 0);
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 0);
        f.placeable_on_item_added(p);
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 1);
        // With items, death leaves it usable.
        f.world.get_mut(p).unwrap().inventory.push(99);
        f.set_placeable_current_health(p, -3);
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 1);
        assert_eq!(f.world.health_of(p), -3);
    }

    /// An active placeable in an area, alive, interactive, holding nothing.
    fn standing(w: &mut World) -> u32 {
        let p = placeable(w);
        w.set_active(p, true);
        let o = w.get_mut(p).unwrap();
        o.state.insert("health", 5);
        o.state.insert("interactive", 1);
        p
    }

    /// `SetCurrentHealth` (0x0074E8E0): the health is stored as given (0x0074E92F), with no clamp to the maximum, above it or
    /// below 0.
    #[test]
    fn set_current_health_0x0074e8e0_stores_the_health_unclamped() {
        let mut w = World::default();
        let p = standing(&mut w);
        w.get_mut(p).unwrap().state.insert("max_health", 10);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 50);
        assert_eq!(f.world.health_of(p), 50);
        f.set_placeable_current_health(p, -7);
        assert_eq!(f.world.health_of(p), -7);
        f.set_placeable_current_health(p, 3);
        assert_eq!(f.world.health_of(p), 3);
    }

    /// `SetCurrentHealth` (0x0074E8E0): at 0 (JG at 0x0074E8EA, so 0 is dead) or below, a placeable holding no item is made not
    /// interactive (`SetObjectInteractive(0)`, 0x0074E905).
    #[test]
    fn set_current_health_0x0074e8e0_at_0_or_below_makes_an_empty_placeable_not_interactive() {
        for health in [0, -1, -20] {
            let mut w = World::default();
            let p = standing(&mut w);
            let mut f = Functions::new(&mut w);
            f.set_placeable_current_health(p, health);
            assert!(
                !crate::world::interact::interactive(f.world.get(p).unwrap()),
                "health {health}"
            );
        }
    }

    /// `SetCurrentHealth` (0x0074E8E0): a dead placeable holding an item (GetItemCount not 0, JNZ at 0x0074E900) keeps its
    /// interactive flag.
    #[test]
    fn set_current_health_0x0074e8e0_leaves_a_placeable_with_items_interactive() {
        let mut w = World::default();
        let p = standing(&mut w);
        let item = loose_item(&mut w);
        w.get_mut(p).unwrap().inventory.push(item);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 0);
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 1);
        f.world.get_mut(p).unwrap().state.insert("interactive", 0);
        f.set_placeable_current_health(p, -4);
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 0);
    }

    /// `SetCurrentHealth` (0x0074E8E0): a health above 0 skips the whole death side (JG 0x0074E92F): an empty placeable not
    /// interactive is not made interactive again, nor an interactive one not.
    #[test]
    fn set_current_health_0x0074e8e0_above_0_leaves_the_interactive_flag() {
        let mut w = World::default();
        let p = standing(&mut w);
        w.get_mut(p).unwrap().state.insert("interactive", 0);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 1);
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 0);
        f.world.get_mut(p).unwrap().state.insert("interactive", 1);
        f.set_placeable_current_health(p, 8);
        assert_eq!(f.world.get(p).unwrap().state["interactive"], 1);
    }

    /// `SetCurrentHealth` (0x0074E8E0): dead, a type removed when dead (`IsRemovedWhenDead` 0x0074D1B0) has its state's walk
    /// patch taken out (`ApplyWalkPatch(+0x658, 1)`, 0x0074E921).
    #[test]
    fn set_current_health_0x0074e8e0_takes_a_removed_types_patch_out_at_death() {
        let mut w = World::default();
        let p = standing(&mut w);
        assert!(crate::world::doors::walk_patch_stamp(w.get(p).unwrap(), || true).is_some());
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 0);
        assert_eq!(crate::world::doors::walk_patch_stamp(w.get(p).unwrap(), || true), None);
    }

    /// `SetCurrentHealth` (0x0074E8E0): dead, a type removed when dead has its collision off (`SetCollisionBlocking(0)` at
    /// 0x0074E92A): the mask written over every shape is Items alone, whatever the object's own was.
    #[test]
    fn set_current_health_0x0074e8e0_turns_a_removed_types_collision_off() {
        for health in [0, -2] {
            let mut w = World::default();
            let p = standing(&mut w);
            let mut f = Functions::new(&mut w);
            f.set_placeable_current_health(p, health);
            let o = w.get(p).unwrap();
            assert_eq!(
                placeable_shapes(o, false, false, || true),
                Shapes::Dead,
                "health {health}"
            );
        }
        assert_eq!(set_collision_blocking(false, 0x8100_0004), DOOR_OPEN_MASK);
    }

    /// A door's mask is `UpdateDoorCollision`'s (0x0074E850: `SetCollisionBlocking(DoorBlocks())`, written again at every
    /// state change), so a door keeps its state's shapes dead or not.
    #[test]
    fn placeable_shapes_of_a_dead_door_stay_its_states() {
        let mut w = World::default();
        let p = standing(&mut w);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 0);
        let o = w.get(p).unwrap();
        assert_eq!(placeable_shapes(o, true, true, || true), Shapes::Door { blocks: true });
        assert_eq!(
            placeable_shapes(o, true, false, || true),
            Shapes::Door { blocks: false }
        );
    }

    /// `SetCurrentHealth` (0x0074E8E0): dead, a type not removed when dead (JZ at 0x0074E913) keeps its patch and its shapes.
    #[test]
    fn set_current_health_0x0074e8e0_leaves_a_staying_types_patch_and_shapes() {
        let mut w = World::default();
        let p = standing(&mut w);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 0);
        let o = w.get(p).unwrap();
        assert!(crate::world::doors::walk_patch_stamp(o, || false).is_some());
        assert_eq!(placeable_shapes(o, false, false, || false), Shapes::Own);
        assert_eq!(placeable_shapes(o, true, true, || false), Shapes::Door { blocks: true });
        assert_eq!(
            placeable_shapes(o, true, false, || false),
            Shapes::Door { blocks: false }
        );
    }

    /// `SetCurrentHealth` (0x0074E8E0): alive, a type removed when dead keeps its patch and its shapes.
    #[test]
    fn set_current_health_0x0074e8e0_above_0_leaves_the_patch_and_shapes() {
        let mut w = World::default();
        let p = standing(&mut w);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 1);
        let o = w.get(p).unwrap();
        assert!(crate::world::doors::walk_patch_stamp(o, || true).is_some());
        assert_eq!(placeable_shapes(o, false, false, || true), Shapes::Own);
        assert_eq!(placeable_shapes(o, true, true, || true), Shapes::Door { blocks: true });
    }

    /// `SetCurrentHealth` (0x0074E8E0): the item test (0x0074E8F9) and the removed-when-dead test (0x0074E90C) are each
    /// made: an empty dead placeable of a removed type is not interactive and loses its patch and collision both.
    #[test]
    fn set_current_health_0x0074e8e0_an_empty_dead_removed_placeable_takes_both_sides() {
        let mut w = World::default();
        let p = standing(&mut w);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 0);
        let o = w.get(p).unwrap();
        assert!(!crate::world::interact::interactive(o));
        assert_eq!(crate::world::doors::walk_patch_stamp(o, || true), None);
        assert_eq!(placeable_shapes(o, false, false, || true), Shapes::Dead);
    }

    /// The shapes of an inactive placeable are out of the scene whether it is dead or not (`shapes_of`): death's Items mask
    /// is for shapes still there.
    #[test]
    fn placeable_shapes_of_an_inactive_dead_placeable_are_off() {
        let mut w = World::default();
        let p = standing(&mut w);
        w.set_active(p, false);
        let mut f = Functions::new(&mut w);
        f.set_placeable_current_health(p, 0);
        assert_eq!(placeable_shapes(w.get(p).unwrap(), true, true, || true), Shapes::Off);
    }

    /// bitm_base's `Projectile` by base item (`CRules::GetInt` on table 6, column 0x15032BB); none for any other cell.
    struct Bitm(Vec<(i32, i32)>);
    impl crate::world::game::Data for Bitm {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::game::items::BITM_BASE || column != "Projectile" {
                return None;
            }
            self.0.iter().find(|(base, _)| *base == row).map(|(_, p)| *p)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// An item of a base item put in a placeable's inventory, at its end.
    fn give(w: &mut World, p: u32, base: i32) -> u32 {
        let id = w.add(
            ObjectType::Item,
            "i",
            "i",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let t = crate::game::items::ItemTemplate {
            base_item: base,
            stack: 1,
            ..Default::default()
        };
        w.get_mut(id).unwrap().item = Some(crate::game::items::ItemData::of(&t));
        w.get_mut(p).unwrap().inventory.push(id);
        id
    }

    fn load(w: &mut World, data: &Bitm, p: u32) -> Option<u32> {
        let mut f = Functions::new(w);
        f.data = Some(data);
        f.placeable_on_anim_event_projectile_load(p)
    }

    fn shot(w: &World, id: u32) -> &crate::game::effects::projectiles::Projectile {
        w.get(id).unwrap().projectile.as_ref().unwrap()
    }

    /// 0x00751454, 0x00751515: no item with a projectile (or no item at all), nothing made and nothing queued.
    #[test]
    fn a_placeable_with_no_projectile_item_makes_nothing() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(5, 0)]);
        let before = w.ids().len();
        assert_eq!(load(&mut w, &data, p), None);
        assert_eq!(w.ids().len(), before);
        give(&mut w, p, 5);
        give(&mut w, p, 6); // no row at all
        let before = w.ids().len();
        assert_eq!(load(&mut w, &data, p), None);
        assert_eq!(w.ids().len(), before);
        assert!(w.get(p).unwrap().creature.loaded.queue.is_empty());
    }

    /// The loop 0x0075146F..0x007514D2: the first item in inventory order with a non-zero Projectile is the one, earlier
    /// ones with 0 passed over, later ones never read.
    #[test]
    fn the_first_item_with_a_projectile_is_the_one_shot() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(5, 0), (7, 3), (8, 4)]);
        give(&mut w, p, 5);
        give(&mut w, p, 7);
        give(&mut w, p, 8);
        let id = load(&mut w, &data, p).unwrap();
        assert_eq!(shot(&w, id).kind, 3);
        assert_eq!(shot(&w, id).base_item, 7);
    }

    /// 0x00751549: the projectile's prj_base row is the item's bitm_base Projectile.
    #[test]
    fn the_projectile_row_is_the_items_bitm_base_projectile() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(9, 11)]);
        give(&mut w, p, 9);
        let id = load(&mut w, &data, p).unwrap();
        assert_eq!(w.get(id).unwrap().kind, ObjectType::Projectile);
        assert_eq!(shot(&w, id).kind, 11);
    }

    /// 0x00751536: the projectile's owner is the placeable.
    #[test]
    fn the_projectile_is_owned_by_the_placeable() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(9, 11)]);
        give(&mut w, p, 9);
        let id = load(&mut w, &data, p).unwrap();
        assert_eq!(shot(&w, id).owner, p);
    }

    /// 0x00751540: the projectile's base item is the chosen item's.
    #[test]
    fn the_projectile_keeps_the_items_base_item() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(9, 11)]);
        give(&mut w, p, 9);
        let id = load(&mut w, &data, p).unwrap();
        assert_eq!(shot(&w, id).base_item, 9);
    }

    /// 0x007514EB: the crust is the item's local ITEM_CRUST; 0 where it has none (0x00702EAA).
    #[test]
    fn the_crust_is_the_items_item_crust_local() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(9, 11)]);
        let item = give(&mut w, p, 9);
        let id = load(&mut w, &data, p).unwrap();
        assert_eq!(shot(&w, id).crust, 0);
        w.get_mut(item).unwrap().locals.ints.insert("ITEM_CRUST".into(), 42);
        let id = load(&mut w, &data, p).unwrap();
        assert_eq!(shot(&w, id).crust, 42);
    }

    /// 0x0075156C: the id goes on the back of the placeable's own projectile queue; the look-at, a creature's, is untouched.
    #[test]
    fn the_projectile_is_queued_last_on_the_placeable() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(9, 11)]);
        give(&mut w, p, 9);
        let before = w.get(p).unwrap().creature.loaded.clone();
        let first = load(&mut w, &data, p).unwrap();
        let second = load(&mut w, &data, p).unwrap();
        let loaded = &w.get(p).unwrap().creature.loaded;
        assert_eq!(loaded.queue, [first, second]);
        assert_eq!(loaded.look_loaded, before.look_loaded);
        assert_eq!(loaded.look_parts, before.look_parts);
    }

    /// 0x00751586 into AddProjectile 0x00679EA0 and `CProjectile::Start` 0x007E8728: the projectile is in the placeable's area.
    #[test]
    fn the_projectile_is_added_in_the_placeables_area() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(9, 11)]);
        give(&mut w, p, 9);
        let id = load(&mut w, &data, p).unwrap();
        let area = w.get(p).unwrap().area;
        assert_eq!(w.get(area).unwrap().kind, ObjectType::Area);
        assert_eq!(w.get(id).unwrap().area, area);
    }

    /// The function writes no target, point or +0x448 (the constructor's -1, 0s and 0: 0x007E857A, 0x007E84C4, 0x007E8568), and
    /// `CProjectile::Update` 0x007E9630 flies only state 2: the loaded projectile is held through the projectiles' updates,
    /// neither flown, landed nor removed, and stays queued.
    #[test]
    fn the_loaded_projectile_is_held_not_flown() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let data = Bitm(vec![(9, 11)]);
        give(&mut w, p, 9);
        let id = load(&mut w, &data, p).unwrap();
        assert!(!shot(&w, id).launched);
        assert_eq!(shot(&w, id).target, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(shot(&w, id).event_target, crate::scripting::value::OBJECT_INVALID);
        let at = w.get(id).unwrap().position;
        for _ in 0..3 {
            w.now += 0.5;
            crate::game::effects::projectiles::fly_projectiles(&mut w, &mut |_, _, _| None, &mut |_, _, _, _| {
                Vec::new()
            });
        }
        assert!(w.next_due().is_none());
        assert!(!shot(&w, id).landed);
        assert_eq!(w.get(id).unwrap().position, at);
        assert_eq!(w.get(p).unwrap().creature.loaded.queue, [id]);
    }

    /// The `placeable_types` TurnRate cell of every row, a float (`ReadFields` 0x00750370 reads it by hash 0x5F75A070).
    struct TurnRate(f32);
    impl crate::world::game::Data for TurnRate {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            (table == 93 && column == "TurnRate").then_some(self.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `read_fields` over a template with these fields by label.
    fn read(fields: &[(&str, i64)]) -> Vec<(&'static str, i32)> {
        read_fields(&|label| fields.iter().find(|f| f.0 == label).map(|f| f.1))
    }

    /// The last write of a state among a pass's, as the object keeps it.
    fn last(state: &[(&'static str, i32)], key: &str) -> Option<i32> {
        state.iter().rev().find(|s| s.0 == key).map(|s| s.1)
    }

    /// 0x00A36E90, 0x00A37050: each field is read with the current value as its default, so a template with none sets nothing
    /// but what `SetCurrentHealth` does with the constructor's health 0 (0x00750491).
    #[test]
    fn read_fields_0x00750370_a_field_the_template_lacks_sets_nothing() {
        assert_eq!(read(&[]), [("interactive", 0)]);
        assert_eq!(read(&[("Health", 5), ("NotAField", 9)]), [("health", 5)]);
    }

    /// AutoRemoveKey (0x0075046A), KeyRequired (0x007507EF) and TrapFlag (0x0075061C) keep the field's low byte; PickLock
    /// (0x007507CD), TrapDisarm (0x007505C7) and TrapDetection (0x007505E6) the whole int.
    #[test]
    fn read_fields_0x00750370_stores_the_lock_and_trap_bytes_and_ints() {
        let state = read(&[
            ("Health", 1),
            ("AutoRemoveKey", 0),
            ("KeyRequired", 0x101),
            ("TrapFlag", 1),
            ("PickLock", 10000),
            ("TrapDisarm", -3),
            ("TrapDetection", 70000),
        ]);
        assert_eq!(last(&state, "auto_remove_key"), Some(0));
        assert_eq!(last(&state, "key_required"), Some(1));
        assert_eq!(last(&state, crate::game::traps::TRAP_FLAG), Some(1));
        assert_eq!(last(&state, "pick_lock_level"), Some(10000));
        assert_eq!(last(&state, "trap_disarm_difficulty"), Some(-3));
        assert_eq!(last(&state, "trap_detection_difficulty"), Some(70000));
    }

    /// `ReadFieldINT` (0x00A37050) answers an INT field the struct has with its value (0x00A37088), not the default: each
    /// of the template's INTs is set as read.
    #[test]
    fn read_field_int_0x00a37050_a_field_present_gives_its_value() {
        let state = read(&[
            ("Health", 1),
            ("PickLock", 25),
            ("TrapDisarm", 40),
            ("TrapDetection", 35),
            ("Rank", 3),
            ("TreasureCategory", 12),
        ]);
        assert_eq!(last(&state, "pick_lock_level"), Some(25));
        assert_eq!(last(&state, "trap_disarm_difficulty"), Some(40));
        assert_eq!(last(&state, "trap_detection_difficulty"), Some(35));
        assert_eq!(last(&state, "rank"), Some(3));
        assert_eq!(last(&state, "treasure_category"), Some(12));
    }

    /// `ReadFieldINT` (0x00A37050) answers a label the struct lacks with the caller's default (0x00A3708F), the object's
    /// own value: none of the INT states is set, while the ones the struct has still are.
    #[test]
    fn read_field_int_0x00a37050_a_field_absent_keeps_the_default() {
        let state = read(&[("Health", 1), ("PickLock", 25)]);
        assert_eq!(last(&state, "pick_lock_level"), Some(25));
        for key in [
            "trap_disarm_difficulty",
            "trap_detection_difficulty",
            "rank",
            "treasure_category",
        ] {
            assert_eq!(last(&state, key), None, "{key}");
        }
    }

    /// `ReadFieldINT` (0x00A37050) gives the field's 32 bits as a signed int (`MOV EAX,[EAX+8]` at 0x00A37088): 0xFFFFFFFF
    /// is -1, and a 0 the struct holds is read and set, not taken for an absent field.
    #[test]
    fn read_field_int_0x00a37050_reads_the_32_bits_signed_and_keeps_a_zero() {
        let state = read(&[
            ("Health", 1),
            ("PickLock", 0xFFFF_FFFF),
            ("Rank", 0),
            ("TreasureCategory", 0),
        ]);
        assert_eq!(last(&state, "pick_lock_level"), Some(-1));
        assert_eq!(last(&state, "rank"), Some(0));
        assert_eq!(last(&state, "treasure_category"), Some(0));
    }

    /// Health and MaxHealth are signed 16-bit (MOVSX at 0x00750485 and 0x007504B9).
    #[test]
    fn read_fields_0x00750370_health_and_max_health_are_signed_words() {
        let state = read(&[("Health", 0x1_0064), ("MaxHealth", 0xFFFF)]);
        assert_eq!(last(&state, "health"), Some(100));
        assert_eq!(last(&state, "max_health"), Some(-1));
    }

    /// `SetCurrentHealth` (0x0074E8E0) is called whatever the template has (0x00750491): below 1, the placeable holding no
    /// item yet, it is made not interactive; at 1 or more it is not.
    #[test]
    fn read_fields_0x00750370_health_below_one_makes_it_not_interactive() {
        assert_eq!(last(&read(&[("Health", 0)]), "interactive"), Some(0));
        assert_eq!(last(&read(&[("Health", -4)]), "interactive"), Some(0));
        assert_eq!(last(&read(&[("MaxHealth", 9)]), "interactive"), Some(0));
        assert_eq!(last(&read(&[("Health", 1)]), "interactive"), None);
    }

    /// Useable is read after the health (0x007506F8) and sets the interactive byte to whether it is non-zero (SETNZ
    /// 0x007506FF), over what the health did.
    #[test]
    fn read_fields_0x00750370_useable_stands_over_the_healths_not_interactive() {
        assert_eq!(last(&read(&[("Health", 0), ("Useable", 1)]), "interactive"), Some(1));
        assert_eq!(last(&read(&[("Health", 9), ("Useable", 0)]), "interactive"), Some(0));
        assert_eq!(last(&read(&[("Health", 9), ("Useable", 7)]), "interactive"), Some(1));
    }

    /// IsBodyBag's byte goes to `SetIsBodyBag` (0x00750696), which keeps it (+0x600).
    #[test]
    fn read_fields_0x00750370_is_body_bag_is_the_flag() {
        assert_eq!(last(&read(&[("IsBodyBag", 1)]), IS_BODY_BAG), Some(1));
        assert_eq!(last(&read(&[("IsBodyBag", 0)]), IS_BODY_BAG), Some(0));
        assert_eq!(last(&read(&[]), IS_BODY_BAG), None);
    }

    /// Static of exactly 1 calls `ForScript_SetPlot(1)` (CMP EAX, 1 at 0x00750731, the call at 0x00750748); any other leaves plot.
    #[test]
    fn read_fields_0x00750370_static_one_makes_it_plot() {
        assert_eq!(last(&read(&[("Static", 1)]), "plot"), Some(1));
        assert_eq!(last(&read(&[("Static", 0)]), "plot"), None);
        assert_eq!(last(&read(&[("Static", 2)]), "plot"), None);
    }

    /// DieWhenEmpty is stored (+0x614, 0x00750813) and a non-zero one sets +0x618 to 1 (0x0075081B); a zero one leaves it.
    #[test]
    fn read_fields_0x00750370_die_when_empty_also_stops_adding() {
        use crate::game::items::loot::{CANNOT_ADD, DESTROY_WHEN_EMPTY};
        let set = read(&[("DieWhenEmpty", 1)]);
        assert_eq!(last(&set, DESTROY_WHEN_EMPTY), Some(1));
        assert_eq!(last(&set, CANNOT_ADD), Some(1));
        let clear = read(&[("DieWhenEmpty", 0)]);
        assert_eq!(last(&clear, DESTROY_WHEN_EMPTY), Some(0));
        assert_eq!(last(&clear, CANNOT_ADD), None);
    }

    /// Rank is stored at +0x6BC (0x0075099B) and TreasureCategory at +0x6C0 (0x007509C1): the states the treasure getters and
    /// the save read.
    #[test]
    fn read_fields_0x00750370_rank_and_treasure_category_are_stored() {
        let state = read(&[("Rank", 3), ("TreasureCategory", 13)]);
        assert_eq!(last(&state, "rank"), Some(3));
        assert_eq!(last(&state, "treasure_category"), Some(13));
    }

    /// The writes come in the function's order: the health's not-interactive (0x00750491) before Useable's (0x00750705), and
    /// Static's plot (0x00750748) is a write of its own for the caller to put after `CCObject::ReadFields`' Plot.
    #[test]
    fn read_fields_0x00750370_writes_in_the_functions_order() {
        let state = read(&[("Useable", 1), ("Static", 1), ("Rank", 2), ("AutoRemoveKey", 1)]);
        assert_eq!(
            state,
            [
                ("auto_remove_key", 1),
                ("interactive", 0),
                ("interactive", 1),
                ("plot", 1),
                ("rank", 2)
            ]
        );
    }

    /// The TurnRate cell replaces the turn rate (+0x63C) only where the table has it (JZ at 0x007508B9): with none the
    /// constructor's 0 stands and a turn ends at once; with one the placeable turns over time.
    #[test]
    fn read_fields_0x00750370_turn_rate_is_the_tables_cell_where_it_has_one() {
        let (mut w, p) = turning(0.0, 90.0);
        placeable_update_turn(&mut w, None, p, 0.1);
        assert!(!still_turning(&w, p));
        let (mut w, p) = turning(0.0, 90.0);
        placeable_update_turn(&mut w, Some(&TurnRate(20.0)), p, 0.1);
        assert!(still_turning(&w, p));
    }

    /// A placeable facing `from`, told to turn to `to`.
    fn turning(from: f32, to: f32) -> (World, u32) {
        let mut w = World::default();
        let p = placeable(&mut w);
        w.get_mut(p).unwrap().set_facing(from);
        placeable_set_facing_angle(&mut w, p, to);
        (w, p)
    }

    fn still_turning(w: &World, p: u32) -> bool {
        w.get(p).unwrap().state.get(TURNING).copied().unwrap_or(0) != 0
    }

    /// `SetFacingAngle` (0x0074BB10, FSTP at 0x0074BB1B): the turn target is the angle as given, a later call's replacing an
    /// earlier one: with no turn rate the update ends on it (0x0074CEF2).
    #[test]
    fn set_facing_angle_0x0074bb10_stores_the_target_replacing_the_earlier() {
        let (mut w, p) = turning(10.0, 50.0);
        placeable_set_facing_angle(&mut w, p, 120.0);
        placeable_update_turn(&mut w, Some(&TurnRate(0.0)), p, 0.1);
        assert!((w.get(p).unwrap().facing() - 120.0).abs() < 1e-3);
        assert!(!still_turning(&w, p));
    }

    /// `SetFacingAngle` (0x0074BB10, 0x0074BB14): the turning flag is set, so the next update turns toward the target.
    #[test]
    fn set_facing_angle_0x0074bb10_begins_the_turn() {
        let mut w = World::default();
        let p = placeable(&mut w);
        assert!(!still_turning(&w, p));
        placeable_set_facing_angle(&mut w, p, 50.0);
        assert!(still_turning(&w, p));
        let before = w.get(p).unwrap().facing();
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 0.1);
        assert!((w.get(p).unwrap().facing() - before).abs() > 1.0);
    }

    /// `SetFacingAngle` (0x0074BB10): nothing but the target and the flag is written; the facing is the same until an update.
    #[test]
    fn set_facing_angle_0x0074bb10_leaves_the_facing_until_an_update() {
        let mut w = World::default();
        let p = placeable(&mut w);
        w.get_mut(p).unwrap().set_facing(30.0);
        let before = w.get(p).unwrap().facing();
        placeable_set_facing_angle(&mut w, p, 100.0);
        assert_eq!(w.get(p).unwrap().facing(), before);
    }

    /// `UpdateTurn` (0x0074CE50): a placeable not turning (+0x6E0 clear, `JZ` 0x0074CE64) keeps its facing.
    #[test]
    fn update_turn_0x0074ce50_a_placeable_not_turning_is_left_alone() {
        let mut w = World::default();
        let p = placeable(&mut w);
        w.get_mut(p).unwrap().set_facing(30.0);
        let before = w.get(p).unwrap().facing();
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 0.1);
        assert_eq!(w.get(p).unwrap().facing(), before);
    }

    /// `UpdateTurn` (0x0074CE50): the placeable turns by its rate times `dt` toward the target, the nearer way (the difference
    /// wrapped by `Angle::Wrap` 0x004EDD70): from 350 to 20 it goes across north.
    #[test]
    fn update_turn_0x0074ce50_turns_at_its_rate_the_nearer_way() {
        let (mut w, p) = turning(10.0, 50.0);
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 0.1);
        assert!((w.get(p).unwrap().facing() - 19.0).abs() < 1e-3);
        let (mut w, p) = turning(350.0, 20.0);
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 0.1);
        assert!(
            (w.get(p).unwrap().facing() + 1.0).abs() < 1e-3,
            "9 degrees across north"
        );
        assert!(still_turning(&w, p));
    }

    /// `UpdateTurn` (0x0074CE50, 0x0074CEFB): a step of rate times `dt` larger than the angle left takes only the angle left, so
    /// the placeable lands on the target and is still turning until an update finds nothing left.
    #[test]
    fn update_turn_0x0074ce50_never_turns_past_the_target() {
        let (mut w, p) = turning(0.0, 5.0);
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 1.0);
        assert!((w.get(p).unwrap().facing() - 5.0).abs() < 1e-3);
        assert!(still_turning(&w, p));
    }

    /// `UpdateTurn` (0x0074CE50): an angle left at or under 1e-6 (0x00B1BC9C, 0x0074CEDE) ends the turn (0x0074CF37) on the
    /// target itself.
    #[test]
    fn update_turn_0x0074ce50_nothing_left_ends_the_turn_on_the_target() {
        let (mut w, p) = turning(0.0, 0.0);
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 0.1);
        assert!(!still_turning(&w, p));
        assert_eq!(w.get(p).unwrap().facing(), 0.0);
    }

    /// `UpdateTurn` (0x0074CE50, 0x0074CEF0): a turn rate of 0 or less ends the turn at once on the target, however far it is.
    #[test]
    fn update_turn_0x0074ce50_no_turn_rate_takes_the_target_at_once() {
        let (mut w, p) = turning(0.0, 135.0);
        placeable_update_turn(&mut w, None, p, 0.016);
        assert!((w.get(p).unwrap().facing() - 135.0).abs() < 1e-3);
        assert!(!still_turning(&w, p));
        let (mut w, p) = turning(0.0, -60.0);
        placeable_update_turn(&mut w, Some(&TurnRate(-5.0)), p, 0.016);
        assert!((w.get(p).unwrap().facing() + 60.0).abs() < 1e-3);
        assert!(!still_turning(&w, p));
    }

    /// `UpdateTurn` (0x0074CE50): `Angle::Wrap` (0x004EDD70) keeps both ends, so a half turn left of 180 turns the positive way and
    /// one of -180 the negative way (the sign test at 0x0074CF14).
    #[test]
    fn update_turn_0x0074ce50_a_half_turn_turns_the_way_of_its_sign() {
        let (mut w, p) = turning(0.0, 180.0);
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 0.1);
        assert!((w.get(p).unwrap().facing() - 9.0).abs() < 1e-3);
        let (mut w, p) = turning(0.0, -180.0);
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 0.1);
        assert!((w.get(p).unwrap().facing() + 9.0).abs() < 1e-3);
    }

    /// `UpdateTurn` (0x0074CE50): an angle left that is not a number (a target that is not one) ends the turn, the unordered
    /// compare at 0x0074CEDE taking the end branch.
    #[test]
    fn update_turn_0x0074ce50_an_angle_that_is_not_a_number_ends_the_turn() {
        let (mut w, p) = turning(0.0, f32::NAN);
        placeable_update_turn(&mut w, Some(&TurnRate(90.0)), p, 0.1);
        assert!(!still_turning(&w, p));
    }

    /// A creature jumped to a placeable lands at the use point nearest it, facing the placeable; with no points, at the placeable,
    /// facing +x: the way of no length made unit by `Vector3::Normalized` (0x00451A30 at 0x007A3DE2) is (1, 0, 0) (0x007A3DC0).
    #[test]
    fn a_jump_to_a_placeable_lands_at_its_nearest_use_point_facing_it() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let (spot, face) = jump_point_of_placeable(&w, p).unwrap();
        assert_eq!((spot, face), (Vec3::ZERO, Vec3::X));
        // The list `CollectNodePoints` (0x00751EA0) filled, +0x698.
        w.get_mut(p).unwrap().creature.use_points = vec![Vec3::new(5.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0)];
        let (spot, face) = jump_point_of_placeable(&w, p).unwrap();
        assert_eq!(spot, Vec3::new(0.0, 2.0, 0.0));
        assert_eq!(face, Vec3::new(0.0, -1.0, 0.0));
    }

    /// `CCPlaceable::GetNearestPointInList` (0x0074F650, 0x0074F686): with no use points, the placeable's own place.
    #[test]
    fn get_nearest_point_in_list_0x0074f650_with_no_points_is_the_placeables_place() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        for from in [Vec3::ZERO, Vec3::new(100.0, -50.0, 7.0)] {
            assert_eq!(nearest_use_point(at, &[], from), at);
        }
    }

    /// 0x0074F6B3..0x0074F742: the nearest point wins, a later nearer one over an earlier farther one.
    #[test]
    fn get_nearest_point_in_list_0x0074f650_takes_the_nearest_point() {
        let points = [
            Vec3::new(10.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(-6.0, 0.0, 0.0),
        ];
        assert_eq!(nearest_use_point(Vec3::ZERO, &points, Vec3::ZERO), points[1]);
        assert_eq!(
            nearest_use_point(Vec3::ZERO, &points, Vec3::new(-5.0, 0.0, 0.0)),
            points[2]
        );
        assert_eq!(
            nearest_use_point(Vec3::ZERO, &points, Vec3::new(9.0, 0.0, 0.0)),
            points[0]
        );
    }

    /// 0x0074F6E3..0x0074F705: the distance is in 3D; height counts as much as the plane.
    #[test]
    fn get_nearest_point_in_list_0x0074f650_measures_in_3d() {
        // Nearer in x and y but 10 up, against one 3 away in the plane.
        let points = [Vec3::new(1.0, 0.0, 10.0), Vec3::new(3.0, 0.0, 0.0)];
        assert_eq!(nearest_use_point(Vec3::ZERO, &points, Vec3::ZERO), points[1]);
        // With the asker up there, the high point is the nearer.
        assert_eq!(
            nearest_use_point(Vec3::ZERO, &points, Vec3::new(0.0, 0.0, 10.0)),
            points[0]
        );
    }

    /// 0x0074F728..0x0074F72F: the best is replaced only on a strictly smaller distance, so of equally near points the first
    /// in the list wins.
    #[test]
    fn get_nearest_point_in_list_0x0074f650_keeps_the_first_of_equal_distances() {
        let points = [
            Vec3::new(9.0, 0.0, 0.0),
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(-2.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 2.0),
        ];
        assert_eq!(nearest_use_point(Vec3::ZERO, &points, Vec3::ZERO), points[1]);
        let mirrored = [points[0], points[2], points[1], points[3]];
        assert_eq!(nearest_use_point(Vec3::ZERO, &mirrored, Vec3::ZERO), points[2]);
    }

    /// 0x0074F69D: with one point it is the answer, even where the placeable itself is nearer the asker.
    #[test]
    fn get_nearest_point_in_list_0x0074f650_takes_a_single_point_over_the_placeables_place() {
        let point = Vec3::new(20.0, 0.0, 0.0);
        assert_eq!(nearest_use_point(Vec3::ZERO, &[point], Vec3::new(0.5, 0.0, 0.0)), point);
    }

    /// `CCPlaceable::InitFields` (0x0074EA90, 0x0074EC82): a new placeable's AutoRemoveKey (+0x5E8) is 1.
    #[test]
    fn init_fields_0x0074ea90_auto_remove_key_is_1() {
        let mut w = World::default();
        let p = placeable(&mut w);
        assert_eq!(w.get(p).unwrap().state.get("auto_remove_key"), Some(&1));
    }

    /// 0x0074ECC8: the lock level (+0x5E0) is 10; 0x0074ECD2: no key is required (+0x5E4 0).
    #[test]
    fn init_fields_0x0074ea90_pick_lock_is_10_and_no_key_required() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let o = w.get(p).unwrap();
        assert_eq!(o.state.get("pick_lock_level"), Some(&10));
        assert_eq!(o.state.get("key_required").copied().unwrap_or(0), 0);
    }

    /// 0x0074EC94: +0x618 (cannot be added to) is 1, so a container emptied before any OpenInventory is made not interactive
    /// (`HandleEmptiedContainer` 0x0074E710).
    #[test]
    fn init_fields_0x0074ea90_a_new_container_cannot_be_added_to_so_emptying_ends_its_use() {
        let mut w = World::default();
        let p = placeable(&mut w);
        assert_eq!(
            w.get(p).unwrap().state.get(crate::game::items::loot::CANNOT_ADD),
            Some(&1)
        );
        Functions::new(&mut w).emptied(p);
        assert_eq!(w.get(p).unwrap().state.get("interactive"), Some(&0));
    }

    /// 0x0074ECFC: destroy-when-empty (+0x614) is 0, so an emptied ordinary container stays in the world.
    #[test]
    fn init_fields_0x0074ea90_an_emptied_container_is_not_destroyed() {
        let mut w = World::default();
        let p = placeable(&mut w);
        assert_eq!(
            w.get(p)
                .unwrap()
                .state
                .get(crate::game::items::loot::DESTROY_WHEN_EMPTY)
                .copied()
                .unwrap_or(0),
            0
        );
        Functions::new(&mut w).emptied(p);
        assert!(w.get(p).is_some());
    }

    /// 0x0074EED0: LootableObjectId (+0x664) is -1: no body-bag creature is linked, so emptying touches no creature.
    #[test]
    fn init_fields_0x0074ea90_links_no_body_bag_creature() {
        let mut w = World::default();
        let p = placeable(&mut w);
        let area = w.get(p).unwrap().area;
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        assert!(!w.get(p).unwrap().state.contains_key("body_bag_of"));
        Functions::new(&mut w).emptied(p);
        assert!(!w.get(c).unwrap().state.contains_key("interactive"));
    }

    /// 0x0074EEC4: health (+0x66C) 0; 0x0074EEF0: the transition byte (+0x6CC) clear; the placeable state 0.
    #[test]
    fn init_fields_0x0074ea90_health_transition_and_state_start_at_zero() {
        let mut w = World::default();
        let p = placeable(&mut w);
        assert_eq!(w.health_of(p), 0);
        let o = w.get(p).unwrap();
        assert_eq!(o.state.get(PLACEABLE_TRANSITION).copied().unwrap_or(0), 0);
        assert_eq!(o.state.get(PLACEABLE_STATE).copied().unwrap_or(0), 0);
        assert!(is_usable_now(o));
    }

    /// A host whose placeable state rows offer Action0 = appearance / 100 + state and Action1 = appearance % 100.
    struct Actions;
    impl crate::world::game::Data for Actions {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
            Some([appearance / 100 + state, 0, 0, appearance % 100, 0, 0, 0])
        }
        fn placeable_state_count(&self, _: i32) -> Option<i32> {
            Some(4)
        }
    }

    /// A placeable in the [`Actions`] host offering Action0 `a0` and Action1 `a1` in state 0, holding `items` items.
    fn offering(w: &mut World, a0: i32, a1: i32, items: usize) -> u32 {
        let p = placeable(w);
        let o = w.get_mut(p).unwrap();
        o.appearance = a0 * 100 + a1;
        o.inventory.extend((0..items).map(|i| 1000 + i as u32));
        p
    }

    fn sparkles(w: &World, p: u32) -> bool {
        placeable_should_show_interactive_effect(w, Some(&Actions), p)
    }

    /// 0x0074E946: with the interactive byte (+0x42C) clear the answer is false, whatever it holds and offers.
    #[test]
    fn should_show_interactive_effect_0x0074e940_is_false_when_not_interactive() {
        let mut w = World::default();
        for a0 in [3, 0xB] {
            let p = offering(&mut w, a0, 0, 2);
            assert!(sparkles(&w, p), "interactive by default");
            w.get_mut(p).unwrap().state.insert("interactive", 0);
            assert!(!sparkles(&w, p));
            w.get_mut(p).unwrap().state.insert("interactive", 1);
            assert!(sparkles(&w, p));
        }
    }

    /// 0x0074E960: an item count of 0 answers false, for any action.
    #[test]
    fn should_show_interactive_effect_0x0074e940_is_false_with_no_items() {
        let mut w = World::default();
        for a0 in [0, 1, 3, 4, 0xB] {
            let p = offering(&mut w, a0, 0, 0);
            assert!(!sparkles(&w, p), "action {a0}");
        }
    }

    /// 0x0074E97A: a primary action of 3 (Unlock) with items shows the effect, with one item or several.
    #[test]
    fn should_show_interactive_effect_0x0074e940_is_true_for_action_3_with_items() {
        let mut w = World::default();
        for n in 1..=3 {
            let p = offering(&mut w, ACTION_UNLOCK, 0, n);
            assert!(sparkles(&w, p), "{n} items");
        }
    }

    /// 0x0074E975: a primary action of 0xB with items shows the effect.
    #[test]
    fn should_show_interactive_effect_0x0074e940_is_true_for_action_0xb_with_items() {
        let mut w = World::default();
        let p = offering(&mut w, 0xB, 0, 1);
        assert!(sparkles(&w, p));
    }

    /// 0x0074E980: any other primary action, 0 among them (no state row, no rules), answers false.
    #[test]
    fn should_show_interactive_effect_0x0074e940_is_false_for_any_other_action() {
        let mut w = World::default();
        for a0 in [0, 1, 2, 4, 5, 10, 12, 0x103, 0x10B] {
            let p = offering(&mut w, a0, 0, 1);
            assert!(!sparkles(&w, p), "action {a0}");
        }
        let p = offering(&mut w, 3, 0, 1);
        assert!(
            !placeable_should_show_interactive_effect(&w, None, p),
            "no rules: GetAction answers 0"
        );
    }

    /// 0x0074E96C `PUSH 0`: only Action0 is asked; an Action1 of 3 or 0xB does not show it, nor hide a primary one.
    #[test]
    fn should_show_interactive_effect_0x0074e940_asks_only_the_primary_action() {
        let mut w = World::default();
        for a1 in [3, 0xB] {
            let p = offering(&mut w, 1, a1, 1);
            assert!(!sparkles(&w, p), "Action1 {a1}");
            let p = offering(&mut w, 0xB, a1, 1);
            assert!(sparkles(&w, p));
        }
    }

    /// GetAction (0x0074C720) reads the current state's row: the answer follows the placeable's state.
    #[test]
    fn should_show_interactive_effect_0x0074e940_follows_the_current_state() {
        let mut w = World::default();
        // State 0 offers 1; state 2 offers 3; state 10 offers 0xB.
        let p = offering(&mut w, 1, 0, 1);
        assert!(!sparkles(&w, p));
        w.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 2);
        assert!(sparkles(&w, p));
        w.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 10);
        assert!(sparkles(&w, p));
    }

    /// Anything not a placeable answers false.
    #[test]
    fn should_show_interactive_effect_0x0074e940_is_false_for_a_non_placeable() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().appearance = 300;
        w.get_mut(c).unwrap().inventory.push(1);
        assert!(!sparkles(&w, c));
    }

    #[test]
    fn a_placeable_with_no_model_has_no_ai_level_and_a_live_one_in_the_controlled_area_has_one() {
        assert_eq!(chosen_ai_level(false, false, true), -1);
        assert_eq!(chosen_ai_level(true, false, true), 1);
        assert_eq!(chosen_ai_level(true, true, true), 0);
    }

    /// placeable_types' `OpenContainerSound` cells: row 7 names `chest_open`, row 8 is empty, every other row is missing, and
    /// no other column or table has anything.
    struct OpenSounds;
    impl crate::world::game::Data for OpenSounds {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            if table != super::PLACEABLE_TYPES || column != "OpenContainerSound" {
                return None;
            }
            match row {
                7 => Some("chest_open".to_owned()),
                8 => Some(String::new()),
                _ => None,
            }
        }
    }

    /// `PlayOpenContainerSound` (0x0074C2B0): the sound is placeable_types' (93, 0x0074C303) `OpenContainerSound` (0x0074C2F7) at
    /// the placeable's appearance row (+0x4F0, 0x0074C2DF).
    #[test]
    fn play_open_container_sound_0x0074c2b0_plays_the_types_open_sound() {
        assert_eq!(
            open_container_sound(Some(&OpenSounds), 7).as_deref(),
            Some("chest_open")
        );
    }

    /// `PlayOpenContainerSound` (0x0074C2B0): an empty cell plays nothing, `ForScript_PlaySound` returning at a name of length 0
    /// (0x005BC819).
    #[test]
    fn play_open_container_sound_0x0074c2b0_an_empty_cell_plays_nothing() {
        assert_eq!(open_container_sound(Some(&OpenSounds), 8), None);
    }

    /// `PlayOpenContainerSound` (0x0074C2B0): a row the table lacks, or no tables, plays nothing (`CRules::GetString` false,
    /// `JZ` 0x0074C314).
    #[test]
    fn play_open_container_sound_0x0074c2b0_a_missing_cell_plays_nothing() {
        assert_eq!(open_container_sound(Some(&OpenSounds), 9), None);
        assert_eq!(open_container_sound(None, 7), None);
    }

    /// A point is over a patch inside its margin and not beyond, whichever way the placeable faces (0x0074DC40).
    #[test]
    fn a_patch_covers_its_cells_and_their_margin_turned_with_the_placeable() {
        // A 2 by 1 cell patch of 1 m cells: cell centres at x 0 and 1, y 0.
        let corners = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 0.0),
        ];
        let up = Vec3::Y;
        assert!(patch_covers(
            &corners,
            1.0,
            up,
            Vec2::new(10.0, 10.0),
            Vec2::new(10.2, 10.1)
        ));
        // `Geometry::PointInPolygon2D` (0x004EB100) sums the angles the corners subtend: a point 0.3 m past the margin sees
        // them over more than a half turn and is taken for inside; one 2.5 m past sees them under it.
        assert!(patch_covers(
            &corners,
            1.0,
            up,
            Vec2::new(10.0, 10.0),
            Vec2::new(10.0, 10.8)
        ));
        assert!(!patch_covers(
            &corners,
            1.0,
            up,
            Vec2::new(10.0, 10.0),
            Vec2::new(10.0, 13.0)
        ));
        // Turned to face +x, the long side lies along y.
        let east = Vec3::X;
        assert!(patch_covers(
            &corners,
            1.0,
            east,
            Vec2::new(10.0, 10.0),
            Vec2::new(10.0, 9.0)
        ));
        assert!(!patch_covers(
            &corners,
            1.0,
            east,
            Vec2::new(10.0, 10.0),
            Vec2::new(14.0, 10.0)
        ));
    }

    /// The patches of the placeables these tests make, by appearance, for state 0 alone: 1 a row of 9 one-metre cells along x,
    /// based at (5, 0) with a padding of 0.25; 2 the same as a column (9 rows, 1 column); 3 a patch of no rows; 4 one of no
    /// columns. Any other appearance has none.
    struct Patches;
    impl crate::world::game::Data for Patches {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn walk_patch(
            &self,
            appearance: i32,
            state: i32,
        ) -> Option<crate::ai::pathfinding::placeable_patch::WalkPatch> {
            if state != 0 {
                return None;
            }
            let (columns, rows) = match appearance {
                1 => (9, 1),
                2 => (1, 9),
                3 => (9, 0),
                4 => (0, 9),
                _ => return None,
            };
            Some(crate::ai::pathfinding::placeable_patch::WalkPatch {
                columns,
                rows,
                cell: 1.0,
                base: Vec2::new(5.0, 0.0),
                padding: 0.25,
                cells: vec![0; (columns * rows).max(0) as usize],
            })
        }
    }

    /// A placeable of `appearance` at (10, 10, 0), faced along `orientation`.
    fn patched(appearance: i32, orientation: Vec3) -> (World, u32) {
        let mut w = World::default();
        let p = placeable(&mut w);
        let o = w.get_mut(p).unwrap();
        o.appearance = appearance;
        o.position = Vec3::new(10.0, 10.0, 0.0);
        o.orientation = orientation;
        (w, p)
    }

    /// Whether the placeable covers the point `offset` from its place.
    fn covers_at(w: &World, p: u32, offset: Vec2) -> bool {
        covers(Some(&Patches), w.get(p).unwrap(), Vec2::new(10.0, 10.0) + offset)
    }

    /// The far end of the row patch of appearance 1 from the placeable's place, unturned: the last cell (column 8) at
    /// 8 x 1 + 0.25 + 5 in x and 0.25 in y.
    const FAR_END: Vec2 = Vec2::new(13.25, 0.25);

    /// `Covers` (0x0074DC40, 0x0074DC84-0x0074DCA1): a state with no patch covers nothing, even the patch's own cells.
    #[test]
    fn covers_0x0074dc40_a_state_with_no_patch_covers_nothing() {
        let (mut w, p) = patched(1, Vec3::Y);
        assert!(covers_at(&w, p, FAR_END));
        w.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 1);
        assert!(!covers_at(&w, p, FAR_END));
        let (w, p) = patched(9, Vec3::Y);
        assert!(!covers_at(&w, p, FAR_END), "an appearance with no patches");
        assert!(!covers(None, w.get(p).unwrap(), Vec2::new(10.0, 10.0)), "no host data");
    }

    /// `Covers` (0x0074DC40, 0x0074DCAB and 0x0074DCB5): a patch of no rows, or of no columns, covers nothing.
    #[test]
    fn covers_0x0074dc40_a_patch_of_no_rows_or_columns_covers_nothing() {
        for appearance in [3, 4] {
            let (w, p) = patched(appearance, Vec3::Y);
            assert!(!covers_at(&w, p, FAR_END), "appearance {appearance}");
            assert!(!covers_at(&w, p, Vec2::new(5.25, 0.25)), "appearance {appearance}");
        }
    }

    /// `Covers` (0x0074DC40): the corners are `CellPosition`'s (0x00A49B70: index x cell + padding + base), x from the column and y
    /// from the row, grown by half a cell: a row patch reaches 8 m along x from its base and a column patch 8 m along y; neither
    /// reaches the other's far end, nor back past its base.
    #[test]
    fn covers_0x0074dc40_takes_the_corner_cells_by_column_and_row() {
        let (w, row) = patched(1, Vec3::Y);
        assert!(covers_at(&w, row, FAR_END));
        assert!(
            covers_at(&w, row, FAR_END + Vec2::new(0.4, 0.0)),
            "inside the half-cell margin"
        );
        // `PointInPolygon2D` (0x004EB100) sums unsigned angles, so a point close outside is still taken for inside; a metre
        // past the grown end the 1 m end subtends well under a quarter turn, and the sum is under a half turn.
        assert!(
            !covers_at(&w, row, FAR_END + Vec2::new(1.5, 0.0)),
            "a metre past the half-cell margin"
        );
        assert!(!covers_at(&w, row, Vec2::new(5.25, 8.25)));
        assert!(!covers_at(&w, row, Vec2::new(-4.0, 0.25)), "back past the base");
        let (w, column) = patched(2, Vec3::Y);
        assert!(covers_at(&w, column, Vec2::new(5.25, 8.25)));
        assert!(!covers_at(&w, column, FAR_END));
    }

    /// `Covers` (0x0074DC40): `Quaternion::FromTo` (0x004EDF80) of +y onto +x turns the patch a quarter turn clockwise about the
    /// placeable's place, (x, y) to (y, -x).
    #[test]
    fn covers_0x0074dc40_turns_the_patch_from_y_onto_the_orientation() {
        let (w, p) = patched(1, Vec3::X);
        assert!(covers_at(&w, p, Vec2::new(FAR_END.y, -FAR_END.x)));
        assert!(!covers_at(&w, p, FAR_END));
        // A vector not unit is made unit first: the same turn.
        let (w, p) = patched(1, Vec3::new(3.0, 0.0, 0.0));
        assert!(covers_at(&w, p, Vec2::new(FAR_END.y, -FAR_END.x)));
    }

    /// `Covers` (0x0074DC40): a never-set orientation (0, 0, 0) is made +x by `FromTo` (`Vec3::normalized_or_x_axis`, 0x004EE000),
    /// so the patch is turned as for a placeable faced along +x, not left as for +y.
    #[test]
    fn covers_0x0074dc40_a_zero_orientation_turns_as_plus_x() {
        let (w, p) = patched(1, Vec3::ZERO);
        assert!(covers_at(&w, p, Vec2::new(FAR_END.y, -FAR_END.x)));
        assert!(!covers_at(&w, p, FAR_END));
    }

    /// `Covers` (0x0074DC40): faced along -y, `FromTo` from exactly `UnitY` is a half turn about +z (0x004EE0CF), (x, y) to (-x, -y).
    #[test]
    fn covers_0x0074dc40_faced_along_minus_y_is_a_half_turn() {
        let (w, p) = patched(1, Vec3::new(0.0, -1.0, 0.0));
        assert!(covers_at(&w, p, -FAR_END));
        assert!(!covers_at(&w, p, FAR_END));
    }

    /// `Covers` (0x0074DC40, `Geometry::PointInPolygon2D` 0x004EB100): x and y alone are tested, so a placeable high above the
    /// point still covers it.
    #[test]
    fn covers_0x0074dc40_ignores_height() {
        let (mut w, p) = patched(1, Vec3::Y);
        w.get_mut(p).unwrap().position.z = 50.0;
        assert!(covers_at(&w, p, FAR_END));
    }

    /// The `placeable_types` (table 93) `Height` of row 4 only.
    struct TopHeight(f32);
    impl crate::world::game::Data for TopHeight {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            (table == 93 && column == "Height" && row == 4).then_some(self.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// With no model the top height is 0, whatever the type's row gives (0x0074CCA1).
    #[test]
    fn a_placeable_with_no_model_has_no_top_height() {
        let mut w = World::default();
        let p = placeable(&mut w);
        w.get_mut(p).unwrap().appearance = 4;
        assert_eq!(super::super::get_height(&w, Some(&TopHeight(2.5)), p, false), 0.0);
    }

    /// The type's non-zero height is the answer as it stands, not less the placeable's z; a NaN is not 0 and is
    /// answered too (0x0074CCD1-0x0074CCE0).
    #[test]
    fn a_types_non_zero_height_is_the_top_height_as_it_stands() {
        assert_eq!(model_top_height(Some(2.5), Some([9.0; 8]), 1.0), 2.5);
        assert_eq!(model_top_height(Some(-1.5), None, 3.0), -1.5);
        assert!(model_top_height(Some(f32::NAN), Some([9.0; 8]), 1.0).is_nan());
    }

    /// The placeable's type row is read by its appearance from `placeable_types`' `Height`, and is answered with the
    /// model, not less the placeable's z (0x0074CCC6).
    #[test]
    fn a_modelled_placeables_height_is_its_types_row() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 0.0, 5.0));
        w.get_mut(p).unwrap().appearance = 4;
        assert_eq!(super::super::get_height(&w, Some(&TopHeight(2.5)), p, true), 2.5);
        w.get_mut(p).unwrap().appearance = 5;
        assert_eq!(
            super::super::get_height(&w, Some(&TopHeight(2.5)), p, true),
            0.0,
            "a row with none, and no box"
        );
    }

    /// A type giving no height, or 0 or -0, leaves the top to the model's box (0x0074CCCF, 0x0074CCE6).
    #[test]
    fn a_type_with_no_or_zero_height_leaves_the_top_to_the_box() {
        assert_eq!(model_top_height(None, Some([9.0; 8]), 1.0), 8.0);
        assert_eq!(model_top_height(Some(0.0), Some([9.0; 8]), 1.0), 8.0);
        assert_eq!(model_top_height(Some(-0.0), Some([9.0; 8]), 1.0), 8.0);
    }

    /// With no type height and no box the top height is 0 (0x0074CE3F).
    #[test]
    fn with_no_type_height_and_no_box_the_top_height_is_0() {
        assert_eq!(model_top_height(None, None, 1.0), 0.0);
        assert_eq!(model_top_height(Some(0.0), None, 1.0), 0.0);
    }

    /// The box's top is its highest corner, wherever it comes in the eight; a later corner replaces the running top only
    /// when greater, so a NaN first corner stays (0x0074CD59-0x0074CE07).
    #[test]
    fn the_boxs_top_is_its_highest_corner() {
        assert_eq!(
            model_top_height(None, Some([1.0, 2.0, 7.0, 3.0, 0.0, 4.0, 5.0, 6.0]), 0.0),
            7.0
        );
        assert_eq!(
            model_top_height(None, Some([9.0, 2.0, 1.0, 3.0, 0.0, 4.0, 5.0, 6.0]), 0.0),
            9.0
        );
        assert_eq!(
            model_top_height(None, Some([1.0, 2.0, 1.0, 3.0, 0.0, 4.0, 5.0, 8.0]), 0.0),
            8.0
        );
        assert_eq!(
            model_top_height(None, Some([1.0, f32::NAN, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 0.0),
            2.0
        );
        assert!(model_top_height(None, Some([f32::NAN, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]), 0.0).is_nan());
    }

    /// The box's top is measured above the placeable's own z (+0x128, 0x0074CE11).
    #[test]
    fn the_boxs_top_is_measured_above_the_placeables_z() {
        assert_eq!(model_top_height(None, Some([4.0; 8]), 1.5), 2.5);
        assert_eq!(model_top_height(None, Some([1.0; 8]), 3.0), -2.0);
    }

    /// A host for `OnModelReady` (0x00751FB0): appearances 1 and 5 have a controller of three states, states 0 and 1 offering
    /// Action0 1 and state 2 no action; placeable_types' RemoveWhenDead is set for row 5 alone; placeable_interactions' row 1
    /// is labelled "Use" with no StrRef; every transition of appearance 1 into state 1 does not loop.
    struct ModelRows;

    impl crate::world::game::Data for ModelRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == PLACEABLE_TYPES && column == "RemoveWhenDead").then_some(i32::from(row == 5))
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 100 && column == "Label" && row == 1).then(|| "Use".to_owned())
        }
        fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
            if !matches!(appearance, 1 | 5) {
                return None;
            }
            match state {
                0 | 1 => Some([1, 0, 0, 0, 0, 0, 0]),
                2 => Some([0; 7]),
                _ => None,
            }
        }
        fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
            matches!(appearance, 1 | 5).then_some(3)
        }
        fn placeable_transition(
            &self,
            appearance: i32,
            _: i32,
            to: i32,
        ) -> Option<crate::world::game::PlaceableTransition> {
            (appearance == 1 && to == 1).then_some(crate::world::game::PlaceableTransition {
                animation: 20,
                tree_loops: Some(Some(false)),
            })
        }
        fn use_points(&self, appearance: i32) -> Vec<Vec3> {
            if appearance == 1 {
                MODEL_USE_POINTS.to_vec()
            } else {
                Vec::new()
            }
        }
    }

    /// Fixture: where the model of [`ModelRows`]' appearance 1 has its two use-point nodes, in its own frame and order.
    const MODEL_USE_POINTS: [Vec3; 2] = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.5)];

    /// `CCPlaceable::CollectNodePoints` (0x00751EA0): one point for each use-point node, in the order the model lists them
    /// (the loop 0x00751F10 to 0x00751F95 over the count of 0x00751EF1); a model with none adds nothing (0x00751EF9 `JLE`).
    #[test]
    fn collect_node_points_0x00751ea0_keeps_a_point_for_each_node_in_the_models_order() {
        let mut w = World::default();
        let p = ready_placeable(&mut w, 1, 0);
        model_ready(&mut w, p, false);
        assert_eq!(w.get(p).unwrap().creature.use_points, MODEL_USE_POINTS);
        let mut w = World::default();
        let bare = ready_placeable(&mut w, 5, 0);
        model_ready(&mut w, bare, false);
        assert!(w.get(bare).unwrap().creature.use_points.is_empty());
    }

    /// 0x00751F52 `FDIVRP` and the three `FMUL`s from 0x00751F64: x, y and z each times the reciprocal of the w.
    #[test]
    fn collect_node_points_0x00751ea0_divides_a_point_by_its_w() {
        assert_eq!(node_point([2.0, 4.0, 6.0, 2.0]), Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(node_point([1.0, 2.0, 3.0, 4.0]), Vec3::new(0.25, 0.5, 0.75));
        assert_eq!(node_point([1.0, -2.0, 3.0, -1.0]), Vec3::new(-1.0, 2.0, -3.0));
        assert_eq!(node_point([7.0, 8.0, 9.0, 1.0]), Vec3::new(7.0, 8.0, 9.0));
    }

    /// 0x00751F45 `FUCOM` against 0 and 0x00751F4E `JNP`: a w equal to 0 (either sign) multiplies by 1 (0x00751F58 `FLD1`);
    /// one that is not a number compares unordered and is divided by like any other.
    #[test]
    fn collect_node_points_0x00751ea0_keeps_a_point_whose_w_is_zero() {
        assert_eq!(node_point([2.0, 4.0, 6.0, 0.0]), Vec3::new(2.0, 4.0, 6.0));
        assert_eq!(node_point([2.0, 4.0, 6.0, -0.0]), Vec3::new(2.0, 4.0, 6.0));
        let unordered = node_point([2.0, 4.0, 6.0, f32::NAN]);
        assert!(unordered.x.is_nan() && unordered.y.is_nan() && unordered.z.is_nan());
    }

    /// 0x00751F8B `push_back` onto +0x698, which nothing in the function clears: a model made again adds its points after
    /// the ones held.
    #[test]
    fn collect_node_points_0x00751ea0_adds_to_the_points_already_held() {
        let mut w = World::default();
        let p = ready_placeable(&mut w, 1, 0);
        model_ready(&mut w, p, false);
        model_ready(&mut w, p, false);
        let held = &w.get(p).unwrap().creature.use_points;
        assert_eq!(held[..2], MODEL_USE_POINTS);
        assert_eq!(held[2..], MODEL_USE_POINTS);
    }

    /// The node's world translation is under the placement `OnModelReady` (0x00751FB0) has just given the model: turned by the
    /// loaded quaternion (+0x140, 0x00752015) and moved to the place (+0x120, 0x00752007). The points are stored then:
    /// a placeable moved after keeps them, and `GetNearestPointInList` (0x0074F650) reads the stored list.
    #[test]
    fn collect_node_points_0x00751ea0_places_the_nodes_by_the_placeables_place_and_quaternion() {
        use crate::math::Quat;
        let mut w = World::default();
        let p = ready_placeable(&mut w, 1, 0);
        let o = w.get_mut(p).unwrap();
        o.position = Vec3::new(10.0, 20.0, 30.0);
        // A quarter turn about z: the model's +x onto +y, its +y onto -x.
        o.load_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        model_ready(&mut w, p, false);
        let held = w.get(p).unwrap().creature.use_points.clone();
        assert_eq!(held.len(), 2);
        assert!((held[0] - Vec3::new(10.0, 21.0, 30.0)).length() < 1e-4, "{:?}", held[0]);
        assert!((held[1] - Vec3::new(8.0, 20.0, 30.5)).length() < 1e-4, "{:?}", held[1]);
        w.get_mut(p).unwrap().position = Vec3::new(8.0, 20.0, 30.0);
        assert_eq!(w.get(p).unwrap().creature.use_points, held);
        let (spot, _) = jump_point_of_placeable(&w, p).unwrap();
        assert_eq!(spot, held[1]);
    }

    /// The use-point nodes are the model file's structs labelled 0x70727375 (`ReadUsePointBlueprint` 0x00590CF0, the
    /// compare at 0x00590E53), each placed under its parents' translation, rotation and scale; other nodes give no point.
    #[test]
    fn collect_node_points_0x00751ea0_takes_the_models_use_point_nodes_under_their_parents() {
        use crate::math::Quat;
        assert_eq!(USE_POINT_NODE.as_bytes(), 0x7072_7375_u32.to_le_bytes());
        let node = |parent, use_point, translation| ModelNode {
            parent,
            use_point,
            translation,
            rotation: Quat::IDENTITY,
            scale: 1.0,
        };
        let nodes = [
            ModelNode {
                rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                scale: 2.0,
                ..node(None, false, Vec3::new(1.0, 0.0, 0.0))
            },
            node(Some(0), true, Vec3::new(1.0, 0.0, 0.0)),
            node(Some(0), false, Vec3::new(0.0, 5.0, 0.0)),
            node(None, true, Vec3::new(0.0, 0.0, 3.0)),
        ];
        let points = use_points_of_model(&nodes);
        assert_eq!(points.len(), 2);
        assert!(
            (points[0] - Vec3::new(1.0, 2.0, 0.0)).length() < 1e-5,
            "{:?}",
            points[0]
        );
        assert_eq!(points[1], Vec3::new(0.0, 0.0, 3.0));
        assert!(use_points_of_model(&nodes[..1]).is_empty());
    }

    /// A placeable of an appearance in its stored state, alive (health 5) and active.
    fn ready_placeable(w: &mut World, appearance: i32, state: i32) -> u32 {
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let o = w.get_mut(p).unwrap();
        o.appearance = appearance;
        o.active = true;
        o.state.insert(PLACEABLE_STATE, state);
        o.state.insert("health", 5);
        p
    }

    fn model_ready(w: &mut World, p: u32, failed: bool) {
        let mut f = Functions::new(w);
        f.data = Some(&ModelRows);
        f.on_model_ready(p, failed);
    }

    /// 0x00751FE2 `CMP [ESP+0x44], 0; JNZ 0x007520BB`: a failed model does nothing, not even for a dead removed-when-dead
    /// placeable in a state with no action.
    #[test]
    fn on_model_ready_0x00751fb0_a_failed_model_does_nothing() {
        let mut w = World::default();
        let p = ready_placeable(&mut w, 5, 2);
        w.get_mut(p).unwrap().state.insert("health", 0);
        model_ready(&mut w, p, true);
        let o = w.get(p).unwrap();
        assert_eq!(o.state.get("interactive"), None);
        assert!(!o.strings.contains_key("action_label"));
        assert!(!o.state.contains_key(super::super::PLACEABLE_STATE_BEFORE));
        assert!(!o.destroy_pending);
    }

    /// 0x00752071 `PUSH 0x1`: the stored state is applied again though it is the one stored (0x0074F9F2), the state left
    /// recorded as that same state (+0x658 read before the write at 0x0074FB20).
    #[test]
    fn on_model_ready_0x00751fb0_applies_the_stored_state_again() {
        let mut w = World::default();
        let p = ready_placeable(&mut w, 1, 1);
        model_ready(&mut w, p, false);
        let o = w.get(p).unwrap();
        assert_eq!(o.state.get(PLACEABLE_STATE), Some(&1));
        assert_eq!(o.state.get(super::super::PLACEABLE_STATE_BEFORE), Some(&1));
    }

    /// 0x0074FA2C `JNZ 0x0074FA8D`: with the instant flag no transition is played and the byte +0x6CC is neither set (a
    /// transition into state 1 that does not loop would set it, 0x0074FA66) nor cleared.
    #[test]
    fn on_model_ready_0x00751fb0_leaves_the_transition_byte() {
        let mut w = World::default();
        let clear = ready_placeable(&mut w, 1, 1);
        model_ready(&mut w, clear, false);
        assert!(!w.get(clear).unwrap().state.contains_key(PLACEABLE_TRANSITION));
        let set = ready_placeable(&mut w, 1, 0);
        w.get_mut(set).unwrap().state.insert(PLACEABLE_TRANSITION, 1);
        model_ready(&mut w, set, false);
        assert_eq!(w.get(set).unwrap().state.get(PLACEABLE_TRANSITION), Some(&1));
    }

    /// 0x0074FB8E..0x0074FBA1: a stored state with Action0 and Action1 both 0 makes the placeable not interactive; one that
    /// offers an action leaves the flag.
    #[test]
    fn on_model_ready_0x00751fb0_a_state_with_no_action_is_not_interactive() {
        let mut w = World::default();
        let none = ready_placeable(&mut w, 1, 2);
        model_ready(&mut w, none, false);
        assert_eq!(w.get(none).unwrap().state.get("interactive"), Some(&0));
        let some = ready_placeable(&mut w, 1, 0);
        model_ready(&mut w, some, false);
        assert_eq!(w.get(some).unwrap().state.get("interactive"), None);
    }

    /// 0x0074FB10 `CMP EDX, [ECX+0x20]; SETGE; SUB; AND`: a stored state at or past the count (3) is stored as 0, and state 0's
    /// row (an action) then decides the interactive flag.
    #[test]
    fn on_model_ready_0x00751fb0_clamps_a_state_past_the_count_to_0() {
        let mut w = World::default();
        for stored in [3, 7] {
            let p = ready_placeable(&mut w, 1, stored);
            model_ready(&mut w, p, false);
            let o = w.get(p).unwrap();
            assert_eq!(o.state.get(PLACEABLE_STATE), Some(&0), "stored {stored}");
            assert_eq!(o.state.get("interactive"), None);
        }
    }

    /// 0x0074FBAA `PUSH 1; CALL RefreshActionLabels`: the labels are the enabled ones of the state's actions, "?" and the
    /// Label where the row has no StrRef, empty for an action of 0.
    #[test]
    fn on_model_ready_0x00751fb0_refreshes_the_action_labels() {
        let mut w = World::default();
        let p = ready_placeable(&mut w, 1, 0);
        model_ready(&mut w, p, false);
        let o = w.get(p).unwrap();
        assert_eq!(o.strings.get("action_label").map(String::as_str), Some("?Use"));
        assert_eq!(o.strings.get("action_label_2").map(String::as_str), Some(""));
    }

    /// 0x0074FAB2 `CMP [ESI+0x66C], 0; JG`, `IsRemovedWhenDead`, slot 0x198 given 0: a dead placeable of a type removed when
    /// dead is destroyed with no delay; one alive, or of a type that stays, is not.
    #[test]
    fn on_model_ready_0x00751fb0_destroys_a_dead_removed_when_dead_placeable_at_once() {
        let mut w = World {
            now: 12.0,
            ..Default::default()
        };
        let dead = ready_placeable(&mut w, 5, 0);
        w.get_mut(dead).unwrap().state.insert("health", 0);
        model_ready(&mut w, dead, false);
        assert_eq!(crate::world::destroy::due_at(&w, dead), Some(12.0));
        let below = ready_placeable(&mut w, 5, 0);
        w.get_mut(below).unwrap().state.insert("health", -3);
        model_ready(&mut w, below, false);
        assert!(w.get(below).unwrap().destroy_pending, "below 0 is dead too");
        let alive = ready_placeable(&mut w, 5, 0);
        model_ready(&mut w, alive, false);
        assert!(!w.get(alive).unwrap().destroy_pending);
        let stays = ready_placeable(&mut w, 1, 0);
        w.get_mut(stays).unwrap().state.insert("health", 0);
        model_ready(&mut w, stays, false);
        assert!(!w.get(stays).unwrap().destroy_pending);
    }

    /// 0x0074F9DB `JZ`: with no state controller the stored state is kept as it is, even past any count, and the interactive
    /// flag and labels are left.
    #[test]
    fn on_model_ready_0x00751fb0_without_a_controller_keeps_the_state() {
        let mut w = World::default();
        let p = ready_placeable(&mut w, 9, 7);
        model_ready(&mut w, p, false);
        let o = w.get(p).unwrap();
        assert_eq!(o.state.get(PLACEABLE_STATE), Some(&7));
        assert_eq!(o.state.get("interactive"), None);
        assert!(!o.strings.contains_key("action_label"));
        // The activity step (0x00752096) still runs: a deactivation pending is carried out.
        w.get_mut(p).unwrap().deactivating = true;
        model_ready(&mut w, p, false);
        assert!(!w.get(p).unwrap().active);
        assert_eq!(w.pictures.activity, [(p, false)]);
    }

    /// 0x0075208B slot 0x6C (`IsActive` 0x00699FA0) handed to slot 0x140 at 0x00752096: an active placeable stays active and an
    /// inactive one inactive, with no change handed to the host's pictures.
    #[test]
    fn on_model_ready_0x00751fb0_keeps_the_activity() {
        let mut w = World::default();
        let on = ready_placeable(&mut w, 1, 0);
        let off = ready_placeable(&mut w, 1, 0);
        w.get_mut(off).unwrap().active = false;
        model_ready(&mut w, on, false);
        model_ready(&mut w, off, false);
        assert!(w.get(on).unwrap().active);
        assert!(!w.get(off).unwrap().active);
        assert!(w.pictures.activity.is_empty());
    }

    /// `IsActive` (0x00699FA0) answers false with a deactivation pending (+0x421), so the activity handed to `SetActive` is
    /// false: such a placeable is made inactive and the change is handed to the host.
    #[test]
    fn on_model_ready_0x00751fb0_a_pending_deactivation_makes_it_inactive() {
        let mut w = World::default();
        let p = ready_placeable(&mut w, 1, 0);
        w.get_mut(p).unwrap().deactivating = true;
        model_ready(&mut w, p, false);
        assert!(!w.get(p).unwrap().active);
        assert!(!w.get(p).unwrap().deactivating, "0x00698D11 clears the pending byte");
        assert_eq!(w.pictures.activity, [(p, false)]);
    }

    /// 0x00752076 before 0x00752096: the state is applied, then the activity set, so an inactive placeable in a state with no
    /// action ends both not interactive and still inactive.
    #[test]
    fn on_model_ready_0x00751fb0_applies_the_state_then_the_activity() {
        let mut w = World::default();
        let p = ready_placeable(&mut w, 1, 2);
        w.get_mut(p).unwrap().active = false;
        model_ready(&mut w, p, false);
        let o = w.get(p).unwrap();
        assert_eq!(o.state.get("interactive"), Some(&0));
        assert!(!o.active);
        assert!(w.pictures.activity.is_empty());
    }
}

/// The world's placeables as the scripts and the pick meet them: a body bag's personal space (0x0074CC30), the end of a
/// placeable's animation (0x0074D200), its state change (0x0074F9D0), what the pick asks (0x00750F90), the door a placeable is
/// (0x00750B10) and what the pointer meets (0x006A8860).
#[cfg(test)]
mod placeable_rule_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::SET_PLACEABLE_STATE;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Value;
    use crate::test_support::world;
    use crate::world::World;
    use crate::world::destroy;
    use crate::world::game::Data;
    use crate::world::game::PlaceableTransition;
    use crate::world::objects::PLACEABLE_STATE;
    use crate::world::objects::PLACEABLE_TRANSITION;
    use crate::world::objects::placeables::can_perform_placeable_action;
    use crate::world::objects::placeables::is_usable_now;
    use crate::world::objects::placeables::placeable_animation_done;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A host with the tables these rules read: apr_base's PerSpace of row 7 (0.5), placeable_types' RemoveWhenDead of row 5, a state
    /// controller of three states for appearance 1 and none for the others, and the transition [0][1] of appearance 1 not looping,
    /// [1][2] looping.
    struct Rows;

    impl Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column) {
                (93, "RemoveWhenDead") => Some(i32::from(row == 5)),
                (0, "Type") => Some(i32::from(matches!(row, 21..=23))),
                _ => None,
            }
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            (table == 2 && column == "PerSpace" && row == 7).then_some(0.5)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            // Only row 22 has an AnimName.
            (table == 0 && column == "AnimName" && row == 22).then(|| "named".to_owned())
        }
        fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
            (appearance == 1 && (0..3).contains(&state)).then_some([1, 0, 0, 0, 0, 0, 0])
        }
        fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
            (appearance == 1).then_some(3)
        }
        fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
            (appearance == 1).then_some(())?;
            match (from, to) {
                (0, 1) => Some(PlaceableTransition {
                    animation: 20,
                    tree_loops: Some(Some(false)),
                }),
                // No tree: the animation table's Type bit 0 decides (row 21 has it).
                (1, 2) => Some(PlaceableTransition {
                    animation: 21,
                    tree_loops: None,
                }),
                // A tree with no node for the named row 22, whose Type has bit 0.
                (2, 0) => Some(PlaceableTransition {
                    animation: 22,
                    tree_loops: Some(None),
                }),
                // A tree whose node loops, for row 23, which has no AnimName.
                (2, 1) => Some(PlaceableTransition {
                    animation: 23,
                    tree_loops: Some(Some(true)),
                }),
                _ => None,
            }
        }
    }

    /// A script command run with the host's tables, as a script's ACTION runs it.
    fn call_with(w: &mut World, command: u16, args: &[Value]) {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&Rows);
        machine.run(&script, &mut f).unwrap();
    }

    /// A placeable of an appearance, in a world.
    fn placeable(w: &mut World, area: u32, appearance: i32) -> u32 {
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().appearance = appearance;
        p
    }

    /// `ScriptCommand::SETPLACEABLESTATE` (0x0065EE60): a placeable is given the state through `ForScript_SetPlaceableState`
    /// (0x0074F9D0, called at 0x0065EEB1), its transition [0][1] played.
    #[test]
    fn set_placeable_state_0x0065ee60_sets_a_placeables_state() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(p), Value::Int(1)]);
        assert_eq!(w.get(p).unwrap().state.get(PLACEABLE_STATE), Some(&1));
        assert!(!is_usable_now(w.get(p).unwrap()), "the transition [0][1] does not loop");
    }

    /// The transition's loop is `AnimBase::IsAnimationLooping` (0x00A5E940) over the placeable's tree: a clip the tree has no node
    /// for takes the table's Type bit 0 (0x00A5E9AA), so the looping transition clears the byte (0x0074FA5B); a row with no
    /// AnimName does not loop whatever its node says (0x00A5E966), so the byte is set (0x0074FA4D).
    #[test]
    fn set_placeable_state_0x0065ee60_asks_is_animation_looping_0x00a5e940_of_the_transition() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        let start = |w: &mut World| {
            let o = w.get_mut(p).unwrap();
            o.state.insert(PLACEABLE_STATE, 2);
            o.state.insert(PLACEABLE_TRANSITION, 1);
        };
        start(&mut w);
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(p), Value::Int(0)]);
        assert_eq!(w.get(p).unwrap().state.get(PLACEABLE_TRANSITION), None);
        start(&mut w);
        w.get_mut(p).unwrap().state.remove(PLACEABLE_TRANSITION);
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(p), Value::Int(1)]);
        assert_eq!(w.get(p).unwrap().state.get(PLACEABLE_TRANSITION), Some(&1));
    }

    /// `ScriptCommand::SETPLACEABLESTATE` (0x0065EE60) passes the instant flag clear (`PUSH 0x0` at 0x0065EEAC): the state the
    /// placeable already has changes nothing (0x0074F9F2), not even the stored state's being written.
    #[test]
    fn set_placeable_state_0x0065ee60_the_same_state_does_nothing() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(p), Value::Int(0)]);
        let o = w.get(p).unwrap();
        assert!(!o.state.contains_key(PLACEABLE_STATE));
        assert!(!o.state.contains_key(PLACEABLE_TRANSITION));
    }

    /// `ScriptCommand::SETPLACEABLESTATE` (0x0065EE60): anything not a placeable is left alone (`GetPlaceableById` 0x005D5B40
    /// null, the `JZ` at 0x0065EEA6), a creature with a placeable's appearance too.
    #[test]
    fn set_placeable_state_0x0065ee60_leaves_anything_not_a_placeable_alone() {
        let (mut w, area) = world();
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().appearance = 1;
        let module = w.module();
        for o in [c, area, module] {
            call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(o), Value::Int(1)]);
            let x = w.get(o).unwrap();
            assert!(!x.state.contains_key(PLACEABLE_STATE), "object {o}");
            assert!(!x.state.contains_key(PLACEABLE_TRANSITION), "object {o}");
        }
    }

    /// `ScriptCommand::SETPLACEABLESTATE` (0x0065EE60): an id that is no object does nothing, and the script runs on
    /// (0x0065EEB6 answers 0); a placeable after it is still set.
    #[test]
    fn set_placeable_state_0x0065ee60_no_object_does_nothing() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        call_with(
            &mut w,
            SET_PLACEABLE_STATE,
            &[Value::Object(crate::scripting::value::OBJECT_INVALID), Value::Int(1)],
        );
        assert!(!w.get(p).unwrap().state.contains_key(PLACEABLE_STATE));
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(p), Value::Int(2)]);
        assert_eq!(w.get(p).unwrap().state.get(PLACEABLE_STATE), Some(&2));
    }

    /// `ScriptCommand::SETPLACEABLESTATE` (0x0065EE60) pops the object first (0x0065EE6D), then the state (0x0065EE8C): the
    /// script's first argument is the placeable, its second the state.
    #[test]
    fn set_placeable_state_0x0065ee60_takes_the_object_then_the_state() {
        let (mut w, area) = world();
        let a = placeable(&mut w, area, 1);
        let b = placeable(&mut w, area, 1);
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(b), Value::Int(2)]);
        assert_eq!(w.get(b).unwrap().state.get(PLACEABLE_STATE), Some(&2));
        assert!(!w.get(a).unwrap().state.contains_key(PLACEABLE_STATE));
    }

    /// `GetBodyBagPersonalSpace` (0x0074CC30): the out-float starts at 0.0 (`FLDZ`, 0x0074CC4D) and the apr_base lookup writes it
    /// only on a hit, so a row with no cell, or no tables, gives 0.0 and not a creature's own personal-space fallback.
    #[test]
    fn get_get_body_bag_personal_space_0x0074cc30_is_zero_where_the_cell_is_missing() {
        assert_eq!(crate::world::doors::get_body_bag_personal_space(Some(&Rows), 7), 0.5);
        assert_eq!(crate::world::doors::get_body_bag_personal_space(Some(&Rows), 8), 0.0);
        assert_eq!(crate::world::doors::get_body_bag_personal_space(None, 7), 0.0);
    }

    /// Fixture: the world time (seconds) the animation ends at.
    const ANIMATION_DONE_AT: f64 = 10.0;
    /// The delay of the destroy the animation's end asks for: 3000 ms (0x0074D200, the slot 0x198 call).
    const REMOVAL_DELAY_MS: f64 = 3000.0;

    /// The destroy's deadline the animation's end at [`ANIMATION_DONE_AT`] asks for.
    fn removal_due() -> Option<f64> {
        Some(ANIMATION_DONE_AT + REMOVAL_DELAY_MS / f64::from(crate::ai::ai_slice::MS_PER_SECOND))
    }

    /// A placeable of appearance `appearance` (Rows: 5 removed when dead, 6 kept) with health `health`, in a transition, its
    /// animation ended at [`ANIMATION_DONE_AT`].
    fn ended(appearance: i32, health: i32) -> (World, u32) {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, appearance);
        w.get_mut(p).unwrap().state.insert(PLACEABLE_TRANSITION, 1);
        w.get_mut(p).unwrap().state.insert("health", health);
        w.now = ANIMATION_DONE_AT;
        placeable_animation_done(&mut w, Some(&Rows), p);
        (w, p)
    }

    /// `OnAnimEventAnimationDone` (0x0074D200, 0x0074D20A): the transition byte (+0x6CC) is cleared before the health test, alive
    /// or dead, removed or kept.
    #[test]
    fn on_anim_event_animation_done_0x0074d200_clears_the_transition_byte_always() {
        for (appearance, health) in [(5, 4), (5, 0), (6, 0), (6, 4)] {
            let (w, p) = ended(appearance, health);
            assert!(
                !w.get(p).unwrap().state.contains_key(PLACEABLE_TRANSITION),
                "appearance {appearance}, health {health}"
            );
        }
    }

    /// `OnAnimEventAnimationDone` (0x0074D200, 0x0074D22D): dead (health 0 and below) on a type removed when dead, slot 0x198 is asked
    /// for a destroy 3000 ms on.
    #[test]
    fn on_anim_event_animation_done_0x0074d200_destroys_a_dead_removed_type_in_3_s() {
        for health in [0, -5] {
            let (w, p) = ended(5, health);
            assert_eq!(destroy::due_at(&w, p), removal_due(), "health {health}");
        }
    }

    /// `OnAnimEventAnimationDone` (0x0074D200, `SetVisibilityTarget(0)` at 0x0074D220): the dead placeable of a removed type fades.
    #[test]
    fn on_anim_event_animation_done_0x0074d200_fades_a_dead_removed_type() {
        let (w, p) = ended(5, 0);
        assert!(!w.get(p).unwrap().scene.shown());
    }

    /// `OnAnimEventAnimationDone` (0x0074D200): a second end while the destroy is pending asks again, and `ForScript_DestroyObject`
    /// (0x00696A60) does nothing with one pending: the first deadline stands.
    #[test]
    fn on_anim_event_animation_done_0x0074d200_keeps_the_first_destroy() {
        let (mut w, p) = ended(5, 0);
        w.now = ANIMATION_DONE_AT + 1.0;
        placeable_animation_done(&mut w, Some(&Rows), p);
        assert_eq!(destroy::due_at(&w, p), removal_due());
    }

    /// `OnAnimEventAnimationDone` (0x0074D200, JG at 0x0074D211): health above 0 skips the fade and the destroy.
    #[test]
    fn on_anim_event_animation_done_0x0074d200_leaves_a_living_placeable() {
        let (w, p) = ended(5, 1);
        assert!(!w.get(p).unwrap().destroy_pending);
        assert!(w.get(p).unwrap().scene.shown());
    }

    /// `OnAnimEventAnimationDone` (0x0074D200, JZ at 0x0074D21A): a dead placeable of a type kept when dead is neither faded nor
    /// destroyed.
    #[test]
    fn on_anim_event_animation_done_0x0074d200_leaves_a_kept_type() {
        let (w, p) = ended(6, 0);
        assert!(!w.get(p).unwrap().destroy_pending);
        assert!(w.get(p).unwrap().scene.shown());
    }

    /// `ForScript_SetPlaceableState` (0x0074F9D0): with no state controller (+0x654 null) it does nothing; a state at or past the
    /// table's count is stored as 0 (0x0074FAEA); a transition animation that does not loop sets the transition byte (+0x6CC), which
    /// keeps the pick off the placeable (`IsUsableNow`, 0x00750F90), and one that loops clears it.
    #[test]
    fn set_placeable_state_0x0074f9d0_needs_a_controller_clamps_the_state_and_marks_the_transition() {
        let (mut w, area) = world();
        let bare = placeable(&mut w, area, 9);
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(bare), Value::Int(1)]);
        assert!(
            !w.get(bare).unwrap().state.contains_key(PLACEABLE_STATE),
            "no controller: nothing"
        );

        let door = placeable(&mut w, area, 1);
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(door), Value::Int(1)]);
        assert_eq!(w.get(door).unwrap().state.get(PLACEABLE_STATE), Some(&1));
        assert!(!is_usable_now(w.get(door).unwrap()), "transition [0][1] does not loop");
        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(door), Value::Int(2)]);
        assert!(is_usable_now(w.get(door).unwrap()), "transition [1][2] loops");

        call_with(&mut w, SET_PLACEABLE_STATE, &[Value::Object(door), Value::Int(7)]);
        assert_eq!(
            w.get(door).unwrap().state.get(PLACEABLE_STATE),
            Some(&0),
            "past the count"
        );
    }

    /// A host for the state change: appearances 1 (kept when dead) and 5 (removed when dead) have a controller of four states,
    /// 0 offering Action0 1, 1 offering Action1 2, 2 offering nothing and 3 offering Action0 4 (Destroy); appearance 9 has none.
    /// The transitions [0][1] and [0][3] do not loop, [1][0] loops, the rest are none. placeable_interactions (100): a row's
    /// StrRef is 10 times it, its DisabledStrRef 100 times it; a string's text is "s" and its id.
    struct States;

    impl Data for States {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column) {
                (93, "RemoveWhenDead") => Some(i32::from(row == 5)),
                (100, "StrRef") => Some(row * 10),
                (100, "DisabledStrRef") => Some(row * 100),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            // Every animation row has a name, so a model's tree decides (`AnimBase::IsAnimationLooping` 0x00A5E966).
            (table == 0 && column == "AnimName").then(|| format!("anim{row}"))
        }
        fn string(&self, id: i32) -> Option<String> {
            Some(format!("s{id}"))
        }
        fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
            if appearance != 1 && appearance != 5 {
                return None;
            }
            match state {
                0 => Some([1, 0, 0, 0, 0, 0, 0]),
                1 => Some([0, 0, 0, 2, 0, 0, 0]),
                2 => Some([0; 7]),
                3 => Some([4, 0, 0, 0, 0, 0, 0]),
                _ => None,
            }
        }
        fn placeable_state_count(&self, appearance: i32) -> Option<i32> {
            (appearance == 1 || appearance == 5).then_some(4)
        }
        fn placeable_transition(&self, appearance: i32, from: i32, to: i32) -> Option<PlaceableTransition> {
            self.placeable_state_count(appearance)?;
            let loops = match (from, to) {
                (0, 1) | (0, 3) => false,
                (1, 0) => true,
                _ => return None,
            };
            Some(PlaceableTransition {
                animation: 30,
                tree_loops: Some(Some(loops)),
            })
        }
    }

    /// `ForScript_SetPlaceableState(state, instant)` with the [`States`] host.
    fn set_state(w: &mut World, p: u32, state: i32, instant: bool) {
        let mut f = Functions::new(w);
        f.data = Some(&States);
        f.for_script_set_placeable_state(p, state, instant);
    }

    fn stored(w: &World, p: u32) -> Option<i32> {
        w.get(p).unwrap().state.get(PLACEABLE_STATE).copied()
    }

    fn transition(w: &World, p: u32) -> Option<i32> {
        w.get(p).unwrap().state.get(PLACEABLE_TRANSITION).copied()
    }

    fn interactive(w: &World, p: u32) -> Option<i32> {
        w.get(p).unwrap().state.get("interactive").copied()
    }

    fn labels(w: &World, p: u32) -> (Option<String>, Option<String>) {
        let o = w.get(p).unwrap();
        (
            o.strings.get("action_label").cloned(),
            o.strings.get("action_label_2").cloned(),
        )
    }

    /// 0x0074F9DB: with no state controller nothing is done, instant or not: no state, no byte, no flag, no labels.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_without_a_controller_does_nothing() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 9);
        for instant in [false, true] {
            set_state(&mut w, p, 2, instant);
            assert_eq!(stored(&w, p), None);
            assert_eq!(transition(&w, p), None);
            assert_eq!(interactive(&w, p), None);
            assert_eq!(labels(&w, p), (None, None));
        }
    }

    /// 0x0074F9F0/0x0074F9F7: the stored state asked again without the instant flag does nothing: the labels are not refreshed and
    /// a state with no action is not made not interactive.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_the_same_state_does_nothing() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 0, false);
        assert_eq!(labels(&w, p), (None, None));
        w.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 2);
        set_state(&mut w, p, 2, false);
        assert_eq!(interactive(&w, p), None);
        assert_eq!(labels(&w, p), (None, None));
    }

    /// 0x0074F9F2: with the instant flag the stored state is applied again: the labels refreshed, a state with no action made not
    /// interactive.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_instant_applies_the_same_state_again() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 0, true);
        assert_eq!(stored(&w, p), Some(0));
        assert_eq!(labels(&w, p).0.as_deref(), Some("s10"));
        w.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 2);
        set_state(&mut w, p, 2, true);
        assert_eq!(interactive(&w, p), Some(0));
    }

    /// 0x0074FB20: the new state is stored and the one it left kept, the transition [old][new] the host plays.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_stores_the_state_and_keeps_the_old() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 1, false);
        assert_eq!(stored(&w, p), Some(1));
        assert_eq!(w.get(p).unwrap().state.get(super::PLACEABLE_STATE_BEFORE), Some(&0));
        set_state(&mut w, p, 3, false);
        assert_eq!(stored(&w, p), Some(3));
        assert_eq!(w.get(p).unwrap().state.get(super::PLACEABLE_STATE_BEFORE), Some(&1));
    }

    /// 0x0074FB10: a state at or past the controller's count (4) is stored as 0; the last state is kept.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_clamps_a_state_past_the_count_to_0() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 3, false);
        assert_eq!(stored(&w, p), Some(3));
        set_state(&mut w, p, 4, false);
        assert_eq!(stored(&w, p), Some(0));
        set_state(&mut w, p, 1, false);
        set_state(&mut w, p, 50, false);
        assert_eq!(stored(&w, p), Some(0));
    }

    /// 0x0074FA66: a transition that does not loop sets the transition byte, and the pick then passes the placeable over.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_a_transition_that_does_not_loop_sets_the_byte() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 1, false);
        assert_eq!(transition(&w, p), Some(1));
        assert!(!is_usable_now(w.get(p).unwrap()));
    }

    /// 0x0074FA78: a looping transition clears a set transition byte.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_a_looping_transition_clears_the_byte() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 1, false);
        assert_eq!(transition(&w, p), Some(1));
        set_state(&mut w, p, 0, false);
        assert_eq!(transition(&w, p).unwrap_or(0), 0);
        assert!(is_usable_now(w.get(p).unwrap()));
    }

    /// 0x0074FA37: with no transition animation the byte stays as it was, set or clear.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_no_transition_leaves_the_byte() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 1, false);
        assert_eq!(transition(&w, p), Some(1));
        // [1][3]: none.
        set_state(&mut w, p, 3, false);
        assert_eq!(transition(&w, p), Some(1));
        w.get_mut(p).unwrap().state.remove(PLACEABLE_TRANSITION);
        // [3][2]: none.
        set_state(&mut w, p, 2, false);
        assert_eq!(transition(&w, p).unwrap_or(0), 0);
    }

    /// 0x0074FA8D..0x0074FAD2: the instant flag leaves the transition byte, and a dead placeable of a type removed when dead is
    /// destroyed with no delay.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_instant_leaves_the_byte_and_destroys_a_dead_removed_type_at_once() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 1, true);
        assert_eq!(
            transition(&w, p),
            None,
            "[0][1] does not loop, but no transition is played"
        );
        w.get_mut(p).unwrap().state.insert(PLACEABLE_TRANSITION, 1);
        set_state(&mut w, p, 0, true);
        assert_eq!(transition(&w, p), Some(1), "[1][0] loops, but the byte is left");

        let doomed = placeable(&mut w, area, 5);
        w.now = 7.0;
        for health in [0, -3] {
            w.get_mut(doomed).unwrap().state.insert("health", health);
            set_state(&mut w, doomed, 1, true);
            assert_eq!(destroy::due_at(&w, doomed), Some(7.0), "health {health}");
        }
    }

    /// `Conversation::ReleaseLookAt` (0x007F2800) on a placeable (0x007F2B2E..0x007F2B57): `SnapToCurrentState` (0x0074FBC0)
    /// applies the state it holds again with the instant flag (`PUSH 0x1` at 0x0074FBC7). The state stays, one with no action
    /// is made not interactive (a script's same-state set would do nothing), a dead one of a type removed when dead is
    /// destroyed at once, and nothing of a creature's release is made for it.
    #[test]
    fn release_look_at_0x007f2800_snaps_a_placeable_to_the_state_it_holds() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 2);
        let doomed = placeable(&mut w, area, 5);
        let o = w.get_mut(doomed).unwrap();
        o.state.insert(PLACEABLE_STATE, 1);
        o.state.insert("health", 0);
        w.now = 7.0;
        let mut f = Functions::new(&mut w);
        f.data = Some(&States);
        assert_eq!(f.release_look_at(p, None), None);
        assert_eq!(f.release_look_at(doomed, None), None);
        assert_eq!(stored(&w, p), Some(2));
        assert_eq!(interactive(&w, p), Some(0));
        assert_eq!(transition(&w, p), None, "no transition is played");
        assert!(!w.get(p).unwrap().destroy_pending);
        assert_eq!(stored(&w, doomed), Some(1));
        assert_eq!(labels(&w, doomed).1.as_deref(), Some("s20"), "the labels made again");
        assert_eq!(destroy::due_at(&w, doomed), Some(7.0));
        assert!(w.release_shown.is_empty());
    }

    /// 0x0074FAB9 JG, 0x0074FAC4 JZ: instant, a dead placeable kept when dead and a living one removed when dead both stay.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_instant_keeps_a_kept_type_and_a_living_one() {
        let (mut w, area) = world();
        let kept = placeable(&mut w, area, 1);
        w.get_mut(kept).unwrap().state.insert("health", 0);
        set_state(&mut w, kept, 1, true);
        assert!(!w.get(kept).unwrap().destroy_pending);
        let alive = placeable(&mut w, area, 5);
        w.get_mut(alive).unwrap().state.insert("health", 1);
        set_state(&mut w, alive, 1, true);
        assert!(!w.get(alive).unwrap().destroy_pending);
    }

    /// 0x0074FA33: the destroy is the instant branch's alone; a script's change leaves a dead removed type to its animation's end.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_without_instant_destroys_nothing() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 5);
        w.get_mut(p).unwrap().state.insert("health", 0);
        set_state(&mut w, p, 1, false);
        assert!(!w.get(p).unwrap().destroy_pending);
        assert_eq!(destroy::due_at(&w, p), None);
    }

    /// 0x0074FB8E..0x0074FBA1: a state offering neither action makes the placeable not interactive.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_a_state_with_no_action_is_not_interactive() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 2, false);
        assert_eq!(interactive(&w, p), Some(0));
        assert!(!is_usable_now(w.get(p).unwrap()));
    }

    /// No `SetObjectInteractive(1)` in the function: a state offering an action (Action0 or Action1 alone) leaves the flag as
    /// it was, not interactive staying so.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_an_action_leaves_the_interactive_flag() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 1, false);
        assert_eq!(interactive(&w, p), None, "Action1 alone");
        set_state(&mut w, p, 2, false);
        assert_eq!(interactive(&w, p), Some(0));
        set_state(&mut w, p, 0, false);
        assert_eq!(
            interactive(&w, p),
            Some(0),
            "Action0 does not make it interactive again"
        );
        set_state(&mut w, p, 1, false);
        assert_eq!(interactive(&w, p), Some(0));
    }

    /// `PlaceableStateTable::GetAction` (0x00A3BAE0), not `CCPlaceable::GetAction`'s plot rule: a plot placeable whose state
    /// offers only Destroy, which it answers as no action, stays interactive.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_reads_the_raw_actions_not_the_plot_rule() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert("plot", 1);
        set_state(&mut w, p, 3, false);
        assert_eq!(super::placeable_action(&w, Some(&States), p, 0), 0);
        assert_eq!(interactive(&w, p), None);
    }

    /// placeable_interactions' Destroy row, the action `CCPlaceable::GetAction` tests (`0074c744 CMP AX,0x4`).
    const DESTROY: i32 = 4;

    /// A host whose appearance 1 has state 0 offering Action0 5 and Action1 6, state 1 offering Destroy in both, and state 2
    /// offering Action0 Destroy and Action1 7; any other appearance has no state controller.
    struct Actions;

    impl Data for Actions {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn placeable_state(&self, appearance: i32, state: i32) -> Option<[i32; 7]> {
            if appearance != 1 {
                return None;
            }
            match state {
                0 => Some([5, 0, 0, 6, 0, 0, 0]),
                1 => Some([DESTROY, 0, 0, DESTROY, 0, 0, 0]),
                2 => Some([DESTROY, 0, 0, 7, 0, 0, 0]),
                _ => None,
            }
        }
    }

    /// A placeable of appearance `appearance` in state `state`, plot or not.
    fn acting(w: &mut World, area: u32, appearance: i32, state: i32, plot: bool) -> u32 {
        let p = placeable(w, area, appearance);
        let o = w.get_mut(p).unwrap();
        o.state.insert(PLACEABLE_STATE, state);
        if plot {
            o.state.insert("plot", 1);
        }
        p
    }

    /// `CCPlaceable::GetAction` (0x0074C720): index 0 is the current state row's Action0 and index 1 its Action1
    /// (`PlaceableStateTable::GetAction` 0x00A3BAE0, the row's +4 + index * 6), read from the state the placeable is in.
    #[test]
    fn get_action_0x0074c720_answers_action0_or_action1_of_the_current_state() {
        let (mut w, area) = world();
        let p = acting(&mut w, area, 1, 0, false);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 0), 5);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 1), 6);
        w.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 2);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 1), 7);
    }

    /// `CCPlaceable::GetAction` (0x0074C720, `TEST ECX,ECX / JZ 0x0074c756` with EAX 0): no state controller (+0x654 null)
    /// answers 0 for either index, as does a host with no tables.
    #[test]
    fn get_action_0x0074c720_is_zero_without_a_state_controller() {
        let (mut w, area) = world();
        let bare = acting(&mut w, area, 9, 0, false);
        let tabled = acting(&mut w, area, 1, 0, false);
        for index in [0, 1] {
            assert_eq!(super::placeable_action(&w, Some(&Actions), bare, index), 0);
            assert_eq!(super::placeable_action(&w, None, tabled, index), 0);
        }
    }

    /// `CCPlaceable::GetAction` (0x0074C744..0x0074C753): a Destroy (4) answers 0 while the plot byte (+0x2C4) is set, at
    /// either index.
    #[test]
    fn get_action_0x0074c720_answers_no_destroy_for_a_plot_placeable() {
        let (mut w, area) = world();
        let p = acting(&mut w, area, 1, 1, true);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 0), 0);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 1), 0);
    }

    /// `CCPlaceable::GetAction` (0x0074C751 `JZ 0x0074c756`): with the plot byte clear a Destroy is answered as it is.
    #[test]
    fn get_action_0x0074c720_answers_destroy_for_a_placeable_not_plot() {
        let (mut w, area) = world();
        let p = acting(&mut w, area, 1, 1, false);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 0), DESTROY);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 1), DESTROY);
    }

    /// `CCPlaceable::GetAction` (0x0074C748 `JNZ 0x0074c756`): a plot placeable answers any action but Destroy unchanged,
    /// and in a row offering both, only the Destroy is cleared.
    #[test]
    fn get_action_0x0074c720_leaves_other_actions_of_a_plot_placeable() {
        let (mut w, area) = world();
        let p = acting(&mut w, area, 1, 0, true);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 0), 5);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 1), 6);
        w.get_mut(p).unwrap().state.insert(PLACEABLE_STATE, 2);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 0), 0);
        assert_eq!(super::placeable_action(&w, Some(&Actions), p, 1), 7);
    }

    /// 0x0074FBAA: every applied change ends with `RefreshActionLabels(true)`: the new state's actions, with the enabled texts.
    #[test]
    fn for_script_set_placeable_state_0x0074f9d0_refreshes_the_labels_enabled() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_state(&mut w, p, 1, false);
        assert_eq!(labels(&w, p), (Some(String::new()), Some("s20".into())));
        set_state(&mut w, p, 0, false);
        assert_eq!(
            labels(&w, p),
            (Some("s10".into()), Some(String::new())),
            "StrRef, not DisabledStrRef"
        );
    }

    /// `IsUsableNow` (0x00750F90): an interactive placeable (+0x42C 1) with its transition byte (+0x6CC) clear is usable now.
    #[test]
    fn is_usable_now_0x00750f90_an_interactive_placeable_with_no_transition_is_usable() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert("interactive", 1);
        w.get_mut(p).unwrap().state.insert(PLACEABLE_TRANSITION, 0);
        assert!(is_usable_now(w.get(p).unwrap()));
    }

    /// 0x00750FA2: the AND with +0x42C 0 gives 0, the transition byte set or not.
    #[test]
    fn is_usable_now_0x00750f90_a_placeable_not_interactive_is_never_usable() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert("interactive", 0);
        assert!(!is_usable_now(w.get(p).unwrap()), "transition clear");
        w.get_mut(p).unwrap().state.insert(PLACEABLE_TRANSITION, 1);
        assert!(!is_usable_now(w.get(p).unwrap()), "transition set");
    }

    /// 0x00750F9F: the transition byte set makes SETZ 0, so an interactive placeable mid-transition is not usable now.
    #[test]
    fn is_usable_now_0x00750f90_needs_the_transition_byte_clear() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert("interactive", 1);
        w.get_mut(p).unwrap().state.insert(PLACEABLE_TRANSITION, 1);
        assert!(!is_usable_now(w.get(p).unwrap()));
    }

    /// 0x00750ED7: the interactive byte (+0x42C) 0 jumps to the XOR at 0x00750EE6, so the answer is 0 whatever the rooms' state.
    #[test]
    fn is_pickable_0x00750ed0_a_placeable_not_interactive_is_never_pickable() {
        use crate::world::rooms::{IN_VIEW, NEVER_SEEN, ROOM_SEEN_STATE, SEEN_BEFORE};
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert("interactive", 0);
        for s in [NEVER_SEEN, IN_VIEW, SEEN_BEFORE] {
            w.get_mut(p).unwrap().state.insert(ROOM_SEEN_STATE, i32::from(s));
            assert!(
                !crate::world::objects::placeables::is_pickable(w.get(p).unwrap()),
                "rooms' state {s}"
            );
        }
    }

    /// 0x00750EDE: an interactive placeable whose rooms' state (+0x6E4) is 1, in view, takes the JZ to the RET with 1.
    #[test]
    fn is_pickable_0x00750ed0_an_interactive_placeable_in_view_is_pickable() {
        use crate::world::rooms::{IN_VIEW, ROOM_SEEN_STATE};
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert("interactive", 1);
        w.get_mut(p).unwrap().state.insert(ROOM_SEEN_STATE, i32::from(IN_VIEW));
        assert!(crate::world::objects::placeables::is_pickable(w.get(p).unwrap()));
    }

    /// 0x00750EE4: an interactive placeable whose rooms' state is not 1 (never seen, seen before but out of view) falls
    /// through to the XOR, 0.
    #[test]
    fn is_pickable_0x00750ed0_an_interactive_placeable_out_of_view_is_not_pickable() {
        use crate::world::rooms::{NEVER_SEEN, ROOM_SEEN_STATE, SEEN_BEFORE};
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert("interactive", 1);
        for s in [NEVER_SEEN, SEEN_BEFORE] {
            w.get_mut(p).unwrap().state.insert(ROOM_SEEN_STATE, i32::from(s));
            assert!(
                !crate::world::objects::placeables::is_pickable(w.get(p).unwrap()),
                "rooms' state {s}"
            );
        }
    }

    /// The rooms' state +0x6E4 is what the update (0x0074D8C0, `SetRoomSeenState` 0x0074BDE0) stored: before any update it is
    /// never seen, so a fresh interactive placeable is not pickable until an update finds its rooms in view.
    #[test]
    fn is_pickable_0x00750ed0_a_placeable_never_updated_is_not_pickable() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        w.get_mut(p).unwrap().state.insert("interactive", 1);
        w.get_mut(p).unwrap().state.remove(crate::world::rooms::ROOM_SEEN_STATE);
        assert!(!crate::world::objects::placeables::is_pickable(w.get(p).unwrap()));
    }

    /// `CCPlaceable::SetLocation` (0x00750B10) registers a door where the RoomIDs are not both -1 and differ (0x00750C19: one may be
    /// -1), scanning every state of the controller for a BlockVis (0x00750BE5), not the first eight.
    #[test]
    fn set_location_0x00750b10_registers_a_door_by_its_rooms_and_every_state() {
        use crate::world::rooms::door_of;
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 90);
        // Only state 10 blocks sight, past the eight the port once scanned; the table has 12 states.
        let blocks = |_: i32, s: i32| (s < 12).then_some(s == 10);
        let rooms = |w: &mut World, a: i32, b: i32| {
            let o = w.get_mut(p).unwrap();
            o.state.insert(crate::world::rooms::ROOM_1, a);
            o.state.insert(crate::world::rooms::ROOM_2, b);
        };
        rooms(&mut w, 7, 3);
        assert!(door_of(w.get(p).unwrap(), blocks).is_some(), "state 10 blocks");
        rooms(&mut w, 7, -1);
        assert!(door_of(w.get(p).unwrap(), blocks).is_some(), "one room of -1");
        rooms(&mut w, -1, -1);
        assert!(door_of(w.get(p).unwrap(), blocks).is_none(), "both -1");
        rooms(&mut w, 4, 4);
        assert!(door_of(w.get(p).unwrap(), blocks).is_none(), "the same room");
    }

    /// `CCPlaceable::SetLocation` (0x00750B10): no door without a state controller (+0x654 null, 0x00750BD8) or without a state
    /// whose BlockVis is set (the loop ends at 0x00750C0E), whatever the rooms.
    #[test]
    fn set_location_0x00750b10_registers_no_door_without_a_blocking_state() {
        use crate::world::rooms::{ROOM_1, ROOM_2, door_of};
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 90);
        let o = w.get_mut(p).unwrap();
        o.state.insert(ROOM_1, 7);
        o.state.insert(ROOM_2, 3);
        assert!(
            door_of(w.get(p).unwrap(), |_, s| (s < 12).then_some(false)).is_none(),
            "no state blocks"
        );
        assert!(door_of(w.get(p).unwrap(), |_, _| None).is_none(), "no controller");
        w.get_mut(p).unwrap().appearance = 0;
        assert!(
            door_of(w.get(p).unwrap(), |_, s| (s < 12).then_some(true)).is_none(),
            "no appearance, no controller"
        );
    }

    /// The SPAWN events queued, each as (creator, target).
    fn spawns(w: &World) -> Vec<(u32, u32)> {
        w.pending_events()
            .iter()
            .filter(|(_, q)| q.event.kind == 3)
            .map(|(_, q)| (q.event.creator, q.event.target))
            .collect()
    }

    /// The class SetLocation as the script's command passes it (mode 0).
    fn set_location(w: &mut World, p: u32, area: u32) {
        crate::game::commands::script_commands::set_location(
            &mut Functions::new(w),
            p,
            area,
            Vec3::new(1.0, 2.0, 0.0),
            crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
        );
    }

    /// `CCPlaceable::SetLocation` (0x00750B10) into an area with +0x6D0 clear and event 3 enabled queues one SPAWN, its creator
    /// and target the placeable (0x00750B8D..0x00750BB1); unlike a creature's, even into the area it is in already.
    #[test]
    fn set_location_0x00750b10_queues_spawn_on_the_first_entry() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_location(&mut w, p, area);
        assert_eq!(spawns(&w), vec![(p, p)]);
        assert_eq!(
            w.get(p).unwrap().state.get(crate::world::area_objects::SPAWNED),
            Some(&1)
        );
    }

    /// 0x00750BBB: +0x6D0 is set to 1 whether or not SPAWN was queued: a second entry queues none, and a placeable whose
    /// event 3 is disabled gets none yet is marked, so enabling it later brings no SPAWN.
    #[test]
    fn set_location_0x00750b10_sets_the_first_entry_flag_either_way() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let p = placeable(&mut w, area, 1);
        set_location(&mut w, p, area);
        set_location(&mut w, p, other);
        assert_eq!(spawns(&w), vec![(p, p)], "one SPAWN for two entries");
        let off = placeable(&mut w, area, 1);
        w.get_mut(off).unwrap().disabled_events.insert(3);
        set_location(&mut w, off, other);
        assert_eq!(
            w.get(off).unwrap().state.get(crate::world::area_objects::SPAWNED),
            Some(&1)
        );
        w.get_mut(off).unwrap().disabled_events.clear();
        set_location(&mut w, off, area);
        assert_eq!(spawns(&w), vec![(p, p)], "the disabled one never spawns");
    }

    /// 0x00750B3C: with no area given the SPAWN step is skipped whole: none queued and +0x6D0 left clear, so the first entry
    /// into an area still spawns it.
    #[test]
    fn set_location_0x00750b10_with_no_area_queues_no_spawn() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, 1);
        set_location(&mut w, p, crate::scripting::value::OBJECT_INVALID);
        assert!(spawns(&w).is_empty());
        assert_eq!(w.get(p).unwrap().state.get(crate::world::area_objects::SPAWNED), None);
        set_location(&mut w, p, area);
        assert_eq!(spawns(&w), vec![(p, p)]);
    }

    /// A creature outside the party (its own backpack), a locked placeable needing a key tagged `key`, and the Unlock action (3).
    fn lock() -> (World, u32, u32) {
        let mut w = World::default();
        let creature = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
        let o = w.get_mut(chest).unwrap();
        o.state.insert("key_required", 1);
        o.strings.insert("key_tag", "key".into());
        (w, creature, chest)
    }

    /// `GUIInventory::OnShow` (0x007314EE) plays the container's `PlayOpenContainerSound` (0x0074C2B0) as OpenInventory opens
    /// the panel on a placeable: the open sound of its type (placeable_types' `OpenContainerSound` at its appearance) is asked for.
    #[test]
    fn play_open_container_sound_0x0074c2b0_plays_as_open_inventory_opens_the_panel() {
        struct Sound;
        impl Data for Sound {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
                None
            }
            fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
                (table == super::PLACEABLE_TYPES && column == "OpenContainerSound" && row == 7)
                    .then(|| "chest_open".to_owned())
            }
        }
        let mut w = World::default();
        let hero = w.hero();
        let area = w.module();
        let chest = placeable(&mut w, area, 7);
        let o = |o: u32| Op::Const(Value::Object(o));
        let ops = vec![
            Op::Const(Value::Int(1)),
            o(hero),
            o(chest),
            Op::Action {
                command: crate::scripting::commands::names::OPEN_INVENTORY,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = Functions::new(&mut w);
        f.data = Some(&Sound);
        Machine::default().run(&script, &mut f).unwrap();
        assert_eq!(w.interface.open_container, Some(chest));
        assert_eq!(w.interface.open_container_sound.as_deref(), Some("chest_open"));
    }

    /// A host for the labels. A placeable's appearance `a0 * 10 + a1` gives a state controller whose every state offers Action0
    /// `a0` and Action1 `a1`. placeable_interactions (100): row 1 has StrRef 11 and DisabledStrRef 12; row 2 has string references
    /// of 0 and its label cells are the column's name and the row; row 3 has no cells at all; row 4 (Destroy) has StrRef 44. A
    /// string's text is "s" and its id.
    struct Interactions;

    impl Data for Interactions {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != 100 {
                return None;
            }
            match (row, column) {
                (1, "StrRef") => Some(11),
                (1, "DisabledStrRef") => Some(12),
                (2, _) => Some(0),
                (4, "StrRef") => Some(44),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == 100 && row != 3).then(|| format!("{column}{row}"))
        }
        fn string(&self, id: i32) -> Option<String> {
            Some(format!("s{id}"))
        }
        fn placeable_state(&self, appearance: i32, _: i32) -> Option<[i32; 7]> {
            Some([appearance / 10, 0, 0, appearance % 10, 0, 0, 0])
        }
        fn placeable_state_count(&self, _: i32) -> Option<i32> {
            Some(1)
        }
    }

    /// `RefreshActionLabels` on a placeable offering `a0` and `a1`, with or without the rules; its two labels after.
    fn refresh(w: &mut World, p: u32, data: Option<&dyn Data>, enabled: bool) -> (String, String) {
        {
            let mut f = Functions::new(w);
            f.data = data;
            f.refresh_action_labels(p, enabled);
        }
        let o = w.get(p).unwrap();
        (o.strings["action_label"].clone(), o.strings["action_label_2"].clone())
    }

    /// A placeable offering Action0 `a0` and Action1 `a1` in the [`Interactions`] host.
    fn offering(w: &mut World, a0: i32, a1: i32) -> u32 {
        let area = w.module();
        placeable(w, area, a0 * 10 + a1)
    }

    /// `RefreshActionLabels` (0x0074C760): without the rules (g_rules null, `JZ` 0x0074C79F) nothing is written.
    #[test]
    fn refresh_action_labels_0x0074c760_does_nothing_without_the_rules() {
        let mut w = World::default();
        let p = offering(&mut w, 1, 1);
        let o = w.get_mut(p).unwrap();
        o.strings.insert("action_label", "old".into());
        o.strings.insert("action_label_2", "old 2".into());
        assert_eq!(refresh(&mut w, p, None, true), ("old".to_owned(), "old 2".to_owned()));
    }

    /// `RefreshActionLabels` (0x0074C760): the first label is GetAction(0)'s and the second GetAction(1)'s; an action of 0 leaves
    /// its label empty (0x0074C7FC, 0x0074C8D0), and both are written whatever they held.
    #[test]
    fn refresh_action_labels_0x0074c760_labels_action0_then_action1_and_none_is_empty() {
        let mut w = World::default();
        let first = offering(&mut w, 1, 0);
        assert_eq!(
            refresh(&mut w, first, Some(&Interactions), true),
            ("s11".to_owned(), String::new())
        );
        let second = offering(&mut w, 0, 1);
        w.get_mut(second).unwrap().strings.insert("action_label", "old".into());
        assert_eq!(
            refresh(&mut w, second, Some(&Interactions), true),
            (String::new(), "s11".to_owned())
        );
    }

    /// `RefreshActionLabels` (0x0074C760): a row with a string reference set is labelled with its text (`LocString::GetText`,
    /// 0x0074C84E).
    #[test]
    fn refresh_action_labels_0x0074c760_a_string_reference_gives_its_text() {
        let mut w = World::default();
        let p = offering(&mut w, 1, 1);
        assert_eq!(
            refresh(&mut w, p, Some(&Interactions), true),
            ("s11".to_owned(), "s11".to_owned())
        );
    }

    /// `RefreshActionLabels` (0x0074C760): a string reference of 0, or none, gives "?" and the row's Label (0x004C35F0 at
    /// 0x0074C8A2); a Label cell missing too gives "?" alone.
    #[test]
    fn refresh_action_labels_0x0074c760_no_string_reference_gives_a_question_mark_and_the_label() {
        let mut w = World::default();
        let p = offering(&mut w, 2, 3);
        assert_eq!(
            refresh(&mut w, p, Some(&Interactions), true),
            ("?Label2".to_owned(), "?".to_owned())
        );
    }

    /// `RefreshActionLabels` (0x0074C760): with `enabled` clear the first label reads DisabledStrRef and DisabledLabel (0x0074C817,
    /// 0x0074C883).
    #[test]
    fn refresh_action_labels_0x0074c760_disabled_reads_the_disabled_columns_for_the_first() {
        let mut w = World::default();
        let by_strref = offering(&mut w, 1, 0);
        assert_eq!(refresh(&mut w, by_strref, Some(&Interactions), false).0, "s12");
        let by_label = offering(&mut w, 2, 0);
        assert_eq!(
            refresh(&mut w, by_label, Some(&Interactions), false).0,
            "?DisabledLabel2"
        );
    }

    /// `RefreshActionLabels` (0x0074C760): the second label reads StrRef (0x0074C8F3) and Label (0x0074C947) whatever `enabled` is.
    #[test]
    fn refresh_action_labels_0x0074c760_the_second_always_reads_the_enabled_columns() {
        let mut w = World::default();
        let by_strref = offering(&mut w, 0, 1);
        assert_eq!(refresh(&mut w, by_strref, Some(&Interactions), false).1, "s11");
        let by_label = offering(&mut w, 0, 2);
        assert_eq!(refresh(&mut w, by_label, Some(&Interactions), false).1, "?Label2");
    }

    /// `RefreshActionLabels` (0x0074C760) labels GetAction's answers (0x0074C7E3): a Destroy (4) on a plot placeable is no action
    /// (0x0074C744), so its label is empty; off a plot placeable it is labelled.
    #[test]
    fn refresh_action_labels_0x0074c760_a_plot_placeables_destroy_has_no_label() {
        let mut w = World::default();
        let p = offering(&mut w, 4, 0);
        assert_eq!(refresh(&mut w, p, Some(&Interactions), true).0, "s44");
        w.get_mut(p).unwrap().state.insert("plot", 1);
        assert_eq!(refresh(&mut w, p, Some(&Interactions), true).0, "");
    }

    /// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0) with a save's struct: the template (0x0074F193), then the saved state
    /// over it (`LoadFromStruct` 0x0074FE30 at 0x0074F1A3), then `FinishLoad` (0x0074F1D2), whose `RefreshActionLabels(true)`
    /// (0x0075298B) labels the state as saved: a template's Destroy on a placeable the save keeps as plot has no label.
    #[test]
    fn load_from_area_instance_0x0074f1a3_a_saved_placeables_labels_are_its_saved_states() {
        let mut w = World::default();
        // The template's: Destroy offered, not plot.
        let p = offering(&mut w, 4, 0);
        // The save's, laid over it.
        w.get_mut(p).unwrap().state.insert("plot", 1);
        // FinishLoad's refresh.
        assert_eq!(
            refresh(&mut w, p, Some(&Interactions), true),
            (String::new(), String::new())
        );
    }

    /// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0) with an .are instance: the template (0x0074F0BE), then the instance's
    /// fields (`ReadFields` at 0x0074F0FA, whose CCObject part reads Plot), then `FinishLoad` (0x0074F1D2), whose
    /// `RefreshActionLabels(true)` (0x0075298B) labels what the instance left: a template's Destroy on an instance that is
    /// plot has no label, and one the instance leaves as its template has the template's.
    #[test]
    fn load_from_area_instance_0x0074f1d2_an_instances_labels_follow_its_own_fields() {
        let mut w = World::default();
        // The template's: Destroy offered, not plot.
        let plot = offering(&mut w, 4, 0);
        let plain = offering(&mut w, 4, 0);
        // The instance's fields over it.
        w.read_instance_reactions(
            plot,
            &crate::world::area::InstanceReactions {
                plot: Some(true),
                ..Default::default()
            },
        );
        w.read_instance_reactions(plain, &crate::world::area::InstanceReactions::default());
        // FinishLoad's refresh.
        assert_eq!(refresh(&mut w, plot, Some(&Interactions), true).0, "");
        assert_eq!(refresh(&mut w, plain, Some(&Interactions), true).0, "s44");
    }

    /// `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0): `FinishLoad` (0x0074F1D2) comes after the saved state (0x0074F1A3), not
    /// before. A refresh made on the template's state alone would be left stale by the save's state laid on after it; only the
    /// refresh after the state gives the labels the placeable keeps.
    #[test]
    fn load_from_area_instance_0x0074f1d2_finish_load_follows_the_saved_state() {
        let mut w = World::default();
        let p = offering(&mut w, 4, 0);
        // A refresh before the save's state labels the template's Destroy...
        assert_eq!(refresh(&mut w, p, Some(&Interactions), true).0, "s44");
        w.get_mut(p).unwrap().state.insert("plot", 1);
        // ...and nothing changes it until the refresh runs again.
        assert_eq!(w.get(p).unwrap().strings["action_label"], "s44");
        assert_eq!(refresh(&mut w, p, Some(&Interactions), true).0, "");
    }

    /// A drawn placeable to make a body bag of.
    fn bag(w: &mut World) -> u32 {
        let area = w.module();
        let bag = placeable(w, area, 1);
        w.get_mut(bag).unwrap().active = true;
        bag
    }

    /// `SetIsBodyBag` (0x0074BD70): a flag set hides the bag (`SetVisibilityTarget(0)` 0x0074BD7E, `SetVisibilityImmediate(0)`
    /// 0x0074BD87): it is not drawn and its target is hidden.
    #[test]
    fn set_is_body_bag_0x0074bd70_a_flag_hides_the_bag() {
        let mut w = World::default();
        let bag = bag(&mut w);
        assert!(crate::world::objects::scene::drawn(&w, bag));
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
        assert!(!crate::world::objects::scene::drawn(&w, bag));
        assert!(!w.get(bag).unwrap().scene.shown());
    }

    /// `SetIsBodyBag` (0x0074BD70): a flag of 0 shows the bag again (0x0074BD99, 0x0074BDA2).
    #[test]
    fn set_is_body_bag_0x0074bd70_no_flag_shows_the_bag() {
        let mut w = World::default();
        let bag = bag(&mut w);
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
        assert!(crate::world::objects::scene::drawn(&w, bag));
        assert!(w.get(bag).unwrap().scene.shown());
    }

    /// `SetIsBodyBag` (0x0074BD70): the change is at once, no fade, even in a mode that fades (explore): the alpha is the
    /// target's straight after the call (`SetVisibilityImmediate` 0x00695C20 stores `GetFadeTargetAlpha`'s, 0x00695C53).
    #[test]
    fn set_is_body_bag_0x0074bd70_the_change_is_immediate() {
        let mut w = World::default();
        w.interface.game_mode = crate::gui::GameMode::Explore;
        let bag = bag(&mut w);
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 1);
        assert_eq!(crate::world::objects::scene::scene_alpha(&w, bag), 0.0);
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
        assert_eq!(crate::world::objects::scene::scene_alpha(&w, bag), 1.0);
    }

    /// `SetIsBodyBag` (0x0074BD70): the flag is kept as given (+0x600 = EDI, 0x0074BD8C and 0x0074BDA7), any non-zero value as
    /// itself, 0 clearing it.
    #[test]
    fn set_is_body_bag_0x0074bd70_keeps_the_flag_as_given() {
        let mut w = World::default();
        let bag = bag(&mut w);
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 7);
        assert_eq!(
            w.get(bag)
                .unwrap()
                .state
                .get(crate::world::objects::placeables::IS_BODY_BAG),
            Some(&7)
        );
        crate::world::objects::placeables::set_is_body_bag(&mut w, bag, 0);
        assert_eq!(
            w.get(bag)
                .unwrap()
                .state
                .get(crate::world::objects::placeables::IS_BODY_BAG),
            Some(&0)
        );
    }

    /// An item of a tag put in the creature's backpack.
    fn give(w: &mut World, creature: u32, tag: &str) {
        let item = w.add(ObjectType::Item, tag, "item", w.module(), Vec3::ZERO);
        w.get_mut(creature).unwrap().inventory.push(item);
    }

    /// 0x006A8860 (0x006A8877): an action but Unlock is enabled, whatever the lock, the key or the abilities.
    #[test]
    fn can_perform_placeable_action_0x006a8860_any_action_but_unlock_is_enabled() {
        let (mut w, creature, chest) = lock();
        for action in [0, 1, 2, 4] {
            assert!(can_perform_placeable_action(&mut w, None, creature, chest, action));
        }
        assert!(!can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
    }

    /// 0x006A8860 (0x006A88AA): a placeable needing no key (+0x5E4 clear), its lock under 10000, and a creature that has
    /// HIDDEN_ROGUE (0xFB4) can unlock it with no key.
    #[test]
    fn can_perform_placeable_action_0x006a8860_hidden_rogue_picks_a_light_lock() {
        let (mut w, creature, chest) = lock();
        w.get_mut(chest).unwrap().state.insert("key_required", 0);
        w.get_mut(chest)
            .unwrap()
            .state
            .insert("pick_lock_level", super::PICK_LOCK_LIMIT - 1);
        assert!(!can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
        w.get_mut(creature).unwrap().abilities.add_ability(super::HIDDEN_ROGUE);
        assert!(can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
    }

    /// 0x006A8860 (`JGE` 0x006A8894): a lock of 10000 or more is not picked by HIDDEN_ROGUE; the key opens it.
    #[test]
    fn can_perform_placeable_action_0x006a8860_a_heavy_lock_needs_the_key() {
        let (mut w, creature, chest) = lock();
        w.get_mut(chest).unwrap().state.insert("key_required", 0);
        w.get_mut(chest)
            .unwrap()
            .state
            .insert("pick_lock_level", super::PICK_LOCK_LIMIT);
        w.get_mut(creature).unwrap().abilities.add_ability(super::HIDDEN_ROGUE);
        assert!(!can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
        give(&mut w, creature, "key");
        assert!(can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
    }

    /// 0x006A8860 (0x006A8888): a placeable that requires its key (+0x5E4 set) is not picked by HIDDEN_ROGUE, light lock or not.
    #[test]
    fn can_perform_placeable_action_0x006a8860_a_required_key_is_not_picked() {
        let (mut w, creature, chest) = lock();
        w.get_mut(chest).unwrap().state.insert("pick_lock_level", 1);
        w.get_mut(creature).unwrap().abilities.add_ability(super::HIDDEN_ROGUE);
        assert!(!can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
    }

    /// 0x006A8860 (`FindByTag` 0x006A88CD, `SETNZ` 0x006A88D4): the key opens it when an item of the placeable's key tag is in the
    /// creature's backpack; an item of another tag does not.
    #[test]
    fn can_perform_placeable_action_0x006a8860_the_key_in_the_backpack_unlocks() {
        let (mut w, creature, chest) = lock();
        give(&mut w, creature, "other");
        assert!(!can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
        give(&mut w, creature, "key");
        assert!(can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
    }

    /// 0x006A8860: `FindByTag` compares the tag exactly, with case (`std::operator==` 0x004C0DE0, a `wstring::compare`).
    #[test]
    fn can_perform_placeable_action_0x006a8860_the_key_tag_is_compared_with_case() {
        let (mut w, creature, chest) = lock();
        give(&mut w, creature, "KEY");
        assert!(!can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
    }

    /// 0x006A8860 (0x006A88B9): the key tag goes to `FindByTag` as it stands: with none, an item with an empty tag opens it.
    #[test]
    fn can_perform_placeable_action_0x006a8860_an_empty_key_tag_matches_an_empty_tag() {
        let (mut w, creature, chest) = lock();
        w.get_mut(chest).unwrap().strings.remove("key_tag");
        give(&mut w, creature, "key");
        assert!(!can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
        give(&mut w, creature, "");
        assert!(can_perform_placeable_action(
            &mut w,
            None,
            creature,
            chest,
            super::ACTION_UNLOCK
        ));
    }

    /// A host whose state controller offers Unlock as every state's Action0 and nothing as Action1, and whose
    /// placeable_interactions rows have no StrRef, so a label is "?" and the name of the column read.
    struct Labels;

    impl Data for Labels {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, column: &str, _: i32, _: &str) -> Option<String> {
            Some(column.to_owned())
        }
        fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
            Some([super::ACTION_UNLOCK, 0, 0, 0, 0, 0, 0])
        }
        fn placeable_state_count(&self, _: i32) -> Option<i32> {
            Some(1)
        }
    }

    /// 0x006A8860 (0x006A88E2, 0x006A88E9): every path refreshes the labels with the answer it returns: the disabled label while
    /// the Unlock cannot be done, the enabled one once it can.
    #[test]
    fn can_perform_placeable_action_0x006a8860_refreshes_the_labels_with_its_answer() {
        let (mut w, creature, chest) = lock();
        let label = |w: &World| w.get(chest).unwrap().strings.get("action_label").cloned();
        let enabled = can_perform_placeable_action(&mut w, Some(&Labels), creature, chest, super::ACTION_UNLOCK);
        assert!(!enabled);
        assert_eq!(label(&w).as_deref(), Some("?DisabledLabel"));
        give(&mut w, creature, "key");
        let enabled = can_perform_placeable_action(&mut w, Some(&Labels), creature, chest, super::ACTION_UNLOCK);
        assert!(enabled);
        assert_eq!(label(&w).as_deref(), Some("?Label"));
    }

    /// Fixture: when the destroy is due (a world time in seconds).
    const DESTROY_DUE: f64 = 30.0;

    /// Fixture: how long after the world's time a second destroy is due (seconds).
    const DESTROY_DELAY: f64 = 5.0;

    /// Fixture: a placeable appearance (any: a destroy is not tied to one).
    const APPEARANCE: i32 = 5;

    /// `DestroyObject` (0x00696A60) sets the flag (+0x2BD) and queues an event 11 in AIMaster's queue, which an area's unload does not
    /// purge (0x00683C80 writes no events); `AIMaster::ProcessEvent` (0x0064A8C0) delivers it by the object's id, so the object rebuilt
    /// under that id when the area comes back is destroyed when it falls due, and an event that falls due while no object answers is
    /// freed (0x0064A9B5).
    #[test]
    fn unload_leaves_a_pending_destroy_queued_for_its_id_until_the_object_comes_back_or_it_falls_due() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, APPEARANCE);
        destroy::queue(&mut w, p, DESTROY_DUE);
        assert!(w.get(p).unwrap().destroy_pending);
        w.unload(&[p]);
        assert!(w.get(p).is_none());
        assert_eq!(destroy::due_at(&w, p), Some(DESTROY_DUE), "the event stays queued");
        // The area comes back before it falls due: the object of that id is destroyed when it is due.
        let back = w.add_as(Some(p), ObjectType::Placeable, "p", "", area, Vec3::ZERO);
        assert_eq!(back, p);
        w.now = DESTROY_DUE;
        w.destroy_due();
        assert!(w.get(p).is_none(), "destroyed as it falls due");
        assert_eq!(destroy::due_at(&w, p), None, "delivered");
        // Falling due while the object is absent: freed with no effect, and nothing is left for a later object of that id.
        let q = placeable(&mut w, area, APPEARANCE);
        let due = w.now + DESTROY_DELAY;
        destroy::queue(&mut w, q, due);
        w.unload(&[q]);
        w.now += DESTROY_DELAY;
        w.destroy_due();
        assert_eq!(destroy::due_at(&w, q), None);
        let later = w.add_as(Some(q), ObjectType::Placeable, "q", "", area, Vec3::ZERO);
        w.destroy_due();
        assert!(w.get(later).is_some());
    }

    /// A save's event 11 (`CAIEvent::ReadBaseFromSave` 0x0079BF60) is queued as read, whether or not its object is in the world yet,
    /// and is what the next save writes (`WriteEventQueue` 0x0064A9D0): the flag is no saved field (`CCObject`'s load 0x00698ED0).
    #[test]
    fn restored_destroy_event_is_queued_for_its_target_and_leaves_the_flag_clear() {
        let (mut w, area) = world();
        let p = placeable(&mut w, area, APPEARANCE);
        assert!(w.restore_plain_event(destroy::DESTROY_EVENT, p, p, DESTROY_DUE));
        assert_eq!(destroy::due_at(&w, p), Some(DESTROY_DUE));
        assert!(!w.get(p).unwrap().destroy_pending);
        w.now = DESTROY_DUE;
        w.destroy_due();
        assert!(w.get(p).is_none());
    }

    /// #242: an inactive placeable never blocks; a door blocks by its state, any other placeable in every state.
    #[test]
    fn a_placeables_shapes_follow_its_activity_and_a_doors_state() {
        assert_eq!(super::shapes_of(false, false, false), super::Shapes::Off);
        assert_eq!(super::shapes_of(false, true, true), super::Shapes::Off);
        assert_eq!(super::shapes_of(true, false, false), super::Shapes::Own);
        assert_eq!(super::shapes_of(true, true, true), super::Shapes::Door { blocks: true });
        assert_eq!(
            super::shapes_of(true, true, false),
            super::Shapes::Door { blocks: false }
        );
    }

    /// 0x0074D382: a blocking door's shapes get the physics object's own groups mask (+0x6D8), whatever it is.
    #[test]
    fn set_collision_blocking_writes_the_doors_own_mask_while_it_blocks() {
        assert_eq!(super::set_collision_blocking(true, 0x8100_0004), 0x8100_0004);
        assert_eq!(super::set_collision_blocking(true, 0x10), 0x10);
        assert_eq!(super::set_collision_blocking(true, 0), 0);
    }

    /// 0x0074D39A: a door that does not block gets 1 (Items), whatever its own mask, so the walkers, sight and the arrows
    /// pass it.
    #[test]
    fn set_collision_blocking_writes_items_alone_while_the_door_is_open() {
        for own in [0x8100_0004, 0x10, 0, u32::MAX] {
            assert_eq!(super::set_collision_blocking(false, own), super::DOOR_OPEN_MASK);
        }
        assert_eq!(super::DOOR_OPEN_MASK, 1);
        let open = super::set_collision_blocking(false, 0x8100_0004);
        assert_eq!(open & crate::ai::movement::controller::MOVE_MASK, 0);
        assert_eq!(
            open & crate::game::combat::attack::line_of_sight::CREATURE_SIGHT_MASK,
            0
        );
        assert_eq!(open & crate::game::combat::projectile::ARROW_MASK, 0);
    }

    /// Opening then closing gives the shapes their own mask back: the mask follows the state of the last call alone.
    #[test]
    fn set_collision_blocking_closing_after_opening_gives_the_own_mask_back() {
        let own = 0x8100_0004;
        let open = super::set_collision_blocking(false, own);
        assert_ne!(open, own);
        assert_eq!(super::set_collision_blocking(true, own), own);
    }

    /// 0x0074E850 calls it for a door alone: only a door's shapes are given a written mask; an inactive door is off.
    #[test]
    fn only_an_active_doors_shapes_take_set_collision_blockings_mask() {
        assert_eq!(super::shapes_of(true, false, false), super::Shapes::Own);
        assert_eq!(super::shapes_of(true, false, true), super::Shapes::Own);
        assert_eq!(super::shapes_of(false, true, false), super::Shapes::Off);
    }
}

#[cfg(test)]
mod tests {
    use super::{get_action_result, row_of};
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    mod ai_update {
        use super::super::{DARKNESS_TOLERANCE, placeable_ai_update, room_darkness};
        use crate::math::Vec3;
        use crate::world::World;
        use crate::world::rooms::{
            IN_VIEW, NEVER_SEEN, ROOM_1, ROOM_2, RoomVisibility, SEEN_BEFORE, SineFade, placeable_room_in_view,
            room_seen_state,
        };
        use crate::world::state::object::ObjectType;

        /// Fixture: the rooms a test names, and a number no room of the area has.
        const A: i32 = 1;
        const B: i32 = 2;
        const NO_ROOM: i32 = 9;

        /// A world with an area and a placeable in it, its RoomIDs `ids` (-1 none).
        fn placeable(ids: [i32; 2]) -> (World, u32) {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            let o = w.get_mut(p).unwrap();
            o.state.insert(ROOM_1, ids[0]);
            o.state.insert(ROOM_2, ids[1]);
            (w, p)
        }

        /// An area's rooms in their states and darknesses, rooms hidden in it.
        fn rooms(states: &[(i32, u8)], dark: &[(i32, f32)]) -> RoomVisibility {
            let mut vis = RoomVisibility {
                engaged: true,
                ..Default::default()
            };
            for &(room, state) in states {
                vis.state.insert(room, state);
            }
            for &(room, d) in dark {
                vis.dark.insert(room, SineFade::settled(d));
            }
            vis
        }

        /// The state a registered door with RoomIDs `ids` is given, the area's rooms in `states`.
        fn door_state(ids: [i32; 2], states: &[(i32, u8)]) -> u8 {
            let (mut w, p) = placeable(ids);
            placeable_ai_update(&mut w, &rooms(states, &[]), p, true, None);
            room_seen_state(w.get(p).unwrap())
        }

        /// 0x0074D968-0x0074D9C2: either RoomID's room in view makes a door's rooms in view, the first or the second; a
        /// RoomID of -1 adds nothing.
        #[test]
        fn ai_update_0x0074d8c0_a_door_with_either_room_in_view_is_in_view() {
            assert_eq!(door_state([A, B], &[(A, IN_VIEW), (B, NEVER_SEEN)]), IN_VIEW);
            assert_eq!(door_state([A, B], &[(A, SEEN_BEFORE), (B, IN_VIEW)]), IN_VIEW);
            assert_eq!(door_state([A, -1], &[(A, IN_VIEW)]), IN_VIEW);
            assert_eq!(door_state([-1, B], &[(B, IN_VIEW)]), IN_VIEW);
        }

        /// 0x0074D9AE-0x0074D9B8: with neither in view, either seen before makes it seen before; else never seen.
        #[test]
        fn ai_update_0x0074d8c0_a_door_is_else_seen_before_else_never_seen() {
            assert_eq!(door_state([A, B], &[(A, NEVER_SEEN), (B, SEEN_BEFORE)]), SEEN_BEFORE);
            assert_eq!(door_state([A, B], &[(A, SEEN_BEFORE), (B, NEVER_SEEN)]), SEEN_BEFORE);
            assert_eq!(door_state([A, B], &[(A, NEVER_SEEN), (B, NEVER_SEEN)]), NEVER_SEEN);
            assert_eq!(door_state([A, -1], &[(A, NEVER_SEEN), (B, IN_VIEW)]), NEVER_SEEN);
        }

        /// 0x0074D97F, 0x0074D99C: a RoomID that names no room of the area (`GetRoomById` null) counts as 0, so the door goes
        /// by its other room, and with that one never seen it is not shown, though it stands in a room in view.
        #[test]
        fn ai_update_0x0074d8c0_a_doors_room_id_of_no_room_counts_as_never_seen() {
            assert_eq!(door_state([A, NO_ROOM], &[(A, SEEN_BEFORE)]), SEEN_BEFORE);
            assert_eq!(door_state([NO_ROOM, A], &[(A, IN_VIEW)]), IN_VIEW);
            let (mut w, p) = placeable([NO_ROOM, A]);
            w.get_mut(p).unwrap().shown_in_room = true;
            placeable_ai_update(&mut w, &rooms(&[(A, NEVER_SEEN), (B, IN_VIEW)], &[]), p, true, Some(B));
            assert_eq!(room_seen_state(w.get(p).unwrap()), NEVER_SEEN);
            assert!(!w.get(p).unwrap().shown_in_room);
        }

        /// 0x0074D8ED-0x0074D95C: a placeable that is no registered door (+0x610 set) takes the state of the room it stands in,
        /// each of them, whatever its RoomIDs (the branch at 0x0074D8EB passes over their reads at 0x0074D968 and
        /// 0x0074D987); standing in none (`GetRoomById` null, 0x0074D8FF) it is never seen.
        #[test]
        fn ai_update_0x0074d8c0_a_placeable_that_is_no_door_takes_its_own_rooms_state() {
            for ids in [[-1, -1], [B, -1], [B, B]] {
                for state in [IN_VIEW, SEEN_BEFORE, NEVER_SEEN] {
                    let (mut w, p) = placeable(ids);
                    placeable_ai_update(&mut w, &rooms(&[(A, state), (B, IN_VIEW)], &[]), p, false, Some(A));
                    assert_eq!(room_seen_state(w.get(p).unwrap()), state, "ids {ids:?}, state {state}");
                }
            }
            let (mut w, p) = placeable([A, -1]);
            placeable_ai_update(&mut w, &rooms(&[(A, IN_VIEW)], &[]), p, false, None);
            assert_eq!(room_seen_state(w.get(p).unwrap()), NEVER_SEEN);
        }

        /// 0x0074D8DD: a placeable in no area (its area the module, no area object) is never seen and not shown, though its
        /// rooms are in view, a door or not; no darkness is asked.
        #[test]
        fn ai_update_0x0074d8c0_a_placeable_in_no_area_is_never_seen() {
            for door in [true, false] {
                let mut w = World::default();
                let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
                let o = w.get_mut(p).unwrap();
                o.state.insert(ROOM_1, A);
                o.state.insert(ROOM_2, B);
                o.shown_in_room = true;
                let vis = rooms(&[(A, IN_VIEW), (B, IN_VIEW)], &[(A, 0.5)]);
                assert_eq!(placeable_ai_update(&mut w, &vis, p, door, Some(A)), None);
                assert_eq!(room_seen_state(w.get(p).unwrap()), NEVER_SEEN, "door {door}");
                assert!(!w.get(p).unwrap().shown_in_room, "door {door}");
            }
        }

        /// 0x0074D9CB-0x0074DA10: the flag is set for in view and seen before, so the placeable is drawn and its effects
        /// emit; cleared for never seen. A placeable that is no door and has no room (+0x41C null) has it cleared too.
        #[test]
        fn ai_update_0x0074d8c0_shown_in_view_or_seen_before() {
            for door in [true, false] {
                for (state, shown) in [(IN_VIEW, true), (SEEN_BEFORE, true), (NEVER_SEEN, false)] {
                    let (mut w, p) = placeable([A, B]);
                    w.get_mut(p).unwrap().shown_in_room = !shown;
                    let vis = rooms(&[(A, state), (B, NEVER_SEEN)], &[]);
                    placeable_ai_update(&mut w, &vis, p, door, Some(A));
                    assert_eq!(w.get(p).unwrap().shown_in_room, shown, "door {door}, state {state}");
                    assert_eq!(
                        crate::world::creature::room_visibility::shown_in_its_room(&w, &vis, p),
                        shown,
                        "drawn, state {state}"
                    );
                    assert_eq!(
                        crate::world::creature::room_visibility::holder_emits(&w, Some(p)),
                        shown,
                        "emits, state {state}"
                    );
                }
            }
            let (mut w, p) = placeable([-1, -1]);
            w.get_mut(p).unwrap().shown_in_room = true;
            placeable_ai_update(&mut w, &rooms(&[(A, IN_VIEW)], &[]), p, false, None);
            assert!(!w.get(p).unwrap().shown_in_room);
            // A door needs no room of its own (0x0074D9E2 passes with +0x610 clear).
            let (mut w, p) = placeable([A, B]);
            placeable_ai_update(&mut w, &rooms(&[(A, IN_VIEW)], &[]), p, true, None);
            assert!(w.get(p).unwrap().shown_in_room);
        }

        /// 0x0074DA19: the state is stored (+0x6E4, `SetRoomSeenState` 0x0074BDE0) and slot 0x1A4 (0x0074CA70) is true for
        /// in view alone: a placeable whose rooms were seen before is shown but not in view.
        #[test]
        fn ai_update_0x0074d8c0_stores_the_state_slot_0x1a4_reads() {
            let (mut w, p) = placeable([A, B]);
            placeable_ai_update(&mut w, &rooms(&[(A, SEEN_BEFORE)], &[]), p, true, None);
            let o = w.get(p).unwrap();
            assert_eq!(room_seen_state(o), SEEN_BEFORE);
            assert!(o.shown_in_room && !placeable_room_in_view(o));
            placeable_ai_update(&mut w, &rooms(&[(A, IN_VIEW)], &[]), p, true, None);
            assert!(placeable_room_in_view(w.get(p).unwrap()));
            placeable_ai_update(&mut w, &rooms(&[(A, NEVER_SEEN)], &[]), p, true, None);
            assert_eq!(room_seen_state(w.get(p).unwrap()), NEVER_SEEN);
        }

        /// The flag is written each update from the rooms with no test of +0x23D or the old value: what a cut's suspension
        /// set (`SuspendForCutscene` 0x0067C980) is cleared by the next update in a never-seen room, and a flag cleared is set
        /// again in a room in view.
        #[test]
        fn ai_update_0x0074d8c0_replaces_what_a_cut_wrote() {
            let (mut w, p) = placeable([A, B]);
            let area = w.get(p).unwrap().area;
            crate::world::creature::room_visibility::suspend_for_cutscene(&mut w, area, true);
            assert!(w.get(p).unwrap().shown_in_room);
            placeable_ai_update(&mut w, &rooms(&[(A, NEVER_SEEN), (B, NEVER_SEEN)], &[]), p, true, None);
            assert!(!w.get(p).unwrap().shown_in_room);
            crate::world::creature::room_visibility::suspend_for_cutscene(&mut w, area, false);
            placeable_ai_update(&mut w, &rooms(&[(A, IN_VIEW)], &[]), p, true, None);
            assert!(w.get(p).unwrap().shown_in_room);
        }

        /// 0x0074D905-0x0074D95A: a placeable that is no door (+0x610 set) keeps its room's darkness (+0x65C) and answers it
        /// for its model's tint alpha (`Object::SetTintAlpha` 0x00546970) on a change, following the room's fade; the same
        /// darkness again answers nothing.
        #[test]
        fn ai_update_0x0074d8c0_gives_the_model_its_rooms_darkness_on_a_change() {
            use crate::world::rooms::DARK_SEEN_BEFORE;
            let (mut w, p) = placeable([-1, -1]);
            let seen = rooms(&[(A, SEEN_BEFORE)], &[(A, DARK_SEEN_BEFORE)]);
            assert_eq!(
                placeable_ai_update(&mut w, &seen, p, false, Some(A)),
                Some(DARK_SEEN_BEFORE)
            );
            assert_eq!(room_darkness(w.get(p).unwrap()), DARK_SEEN_BEFORE);
            assert_eq!(placeable_ai_update(&mut w, &seen, p, false, Some(A)), None, "unchanged");
            let fading = rooms(&[(A, IN_VIEW)], &[(A, 0.35)]);
            assert_eq!(placeable_ai_update(&mut w, &fading, p, false, Some(A)), Some(0.35));
            let lit = rooms(&[(A, IN_VIEW)], &[(A, 0.0)]);
            assert_eq!(placeable_ai_update(&mut w, &lit, p, false, Some(A)), Some(0.0));
            assert_eq!(room_darkness(w.get(p).unwrap()), 0.0);
        }

        /// +0x65C starts at 0.0 (`InitFields` 0x0074EA90, 0x0074EE0C): a room at darkness 0 gives the model nothing, nor a move
        /// within 1e-6 (0x00B1BC9C); one beyond it does. A door, or a placeable standing in no room, is never given one and
        /// its kept darkness stays.
        #[test]
        fn ai_update_0x0074d8c0_the_darkness_starts_at_zero_and_moves_beyond_the_tolerance() {
            let (mut w, p) = placeable([-1, -1]);
            assert_eq!(room_darkness(w.get(p).unwrap()), 0.0);
            let at = |d: f32| rooms(&[(A, IN_VIEW)], &[(A, d)]);
            assert_eq!(placeable_ai_update(&mut w, &at(0.0), p, false, Some(A)), None);
            assert_eq!(
                placeable_ai_update(&mut w, &at(DARKNESS_TOLERANCE / 2.0), p, false, Some(A)),
                None
            );
            assert_eq!(room_darkness(w.get(p).unwrap()), 0.0, "kept only on a change");
            assert_eq!(placeable_ai_update(&mut w, &at(0.5), p, false, Some(A)), Some(0.5));
            assert_eq!(placeable_ai_update(&mut w, &at(0.25), p, false, None), None, "no room");
            assert_eq!(room_darkness(w.get(p).unwrap()), 0.5);
            let (mut w, p) = placeable([A, -1]);
            assert_eq!(placeable_ai_update(&mut w, &at(0.5), p, true, Some(A)), None, "a door");
            assert_eq!(room_darkness(w.get(p).unwrap()), 0.0);
        }
    }

    /// A row: Action0 1 (Success0 2, Success0a 4), Action1 5 (Success1 6, Success1a 7).
    const ROW: [i32; 7] = [1, 2, 4, 5, 6, 7, 0];

    /// 0x00A3BB27: an action of 0 answers nothing, even where the row lists 0 as an action.
    #[test]
    fn get_action_result_0x00a3bb10_an_action_of_0_matches_nothing() {
        assert_eq!(get_action_result([0, 2, 4, 0, 6, 7, 0], 0, false), None);
        assert_eq!(get_action_result([0, 2, 4, 0, 6, 7, 0], 0, true), None);
    }

    /// The loop at 0x00A3BB40 stops at the first match: an action that is both Action0 and Action1 takes Action0's result.
    #[test]
    fn get_action_result_0x00a3bb10_action0_is_tried_before_action1() {
        assert_eq!(get_action_result([1, 2, 4, 1, 6, 7, 0], 1, false), Some(2));
        assert_eq!(get_action_result([1, 2, 4, 1, 6, 7, 0], 1, true), Some(4));
        assert_eq!(get_action_result(ROW, 5, false), Some(6));
    }

    /// 0x00A3BB63 without the variation (SuccessN), 0x00A3BB70 with it (SuccessNa), for either entry.
    #[test]
    fn get_action_result_0x00a3bb10_the_variation_picks_success_a() {
        assert_eq!(get_action_result(ROW, 1, false), Some(2));
        assert_eq!(get_action_result(ROW, 1, true), Some(4));
        assert_eq!(get_action_result(ROW, 5, false), Some(6));
        assert_eq!(get_action_result(ROW, 5, true), Some(7));
    }

    /// 0x00A3BB52: an action in neither entry answers nothing.
    #[test]
    fn get_action_result_0x00a3bb10_an_action_in_neither_entry_answers_nothing() {
        assert_eq!(get_action_result(ROW, 3, false), None);
        assert_eq!(get_action_result(ROW, 3, true), None);
    }

    /// `MOVZX EBX, word ptr [EDX]` / `CMP EBX, EDI` at 0x00A3BB40: the entry's 16 bits against the whole action. -1 never
    /// matches, a row's -1 included; an action past 0xFFFF matches none whose low bits it shares; the row's -1 is 0xFFFF.
    #[test]
    fn get_action_result_0x00a3bb10_compares_the_entrys_16_bits_with_the_whole_action() {
        assert_eq!(get_action_result([-1, 2, 4, 0, 0, 0, 0], -1, false), None);
        assert_eq!(get_action_result(ROW, 0x1_0001, false), None);
        assert_eq!(get_action_result([-1, 2, 4, 0, 0, 0, 0], 0xFFFF, false), Some(2));
    }

    /// The MOVZX at 0x00A3BB63 and 0x00A3BB70: the result's 16 bits; -1 is 0xFFFF, which the caller takes for none
    /// (`CMP AX, 0xffff` at 0x0074FC40).
    #[test]
    fn get_action_result_0x00a3bb10_answers_the_results_16_bits_and_0xffff_is_none() {
        assert_eq!(get_action_result([1, -1, -1, 0, 0, 0, 0], 1, false), None);
        assert_eq!(get_action_result([1, -1, -1, 0, 0, 0, 0], 1, true), None);
        assert_eq!(get_action_result([1, 0xFFFF, 0, 0, 0, 0, 0], 1, false), None);
        assert_eq!(get_action_result([1, 0x1_0002, 0, 0, 0, 0, 0], 1, false), Some(2));
    }

    /// A controller of two states, 0 and 1, both [`ROW`].
    struct TwoStates;

    impl crate::world::game::Data for TwoStates {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn placeable_state(&self, _: i32, state: i32) -> Option<[i32; 7]> {
            (0..2).contains(&state).then_some(ROW)
        }
    }

    /// 0x00A3BB1B and 0x00A3BB20: a state below 0 or not below the controller's count answers nothing, as the caller
    /// (0x0074FC38) asks it of the placeable's current state's row.
    #[test]
    fn get_action_result_0x00a3bb10_a_state_outside_the_table_answers_nothing() {
        let mut world = World::default();
        let p = world.add(ObjectType::Placeable, "p", "p", world.module(), Vec3::ZERO);
        let result =
            |w: &World, state| row_of(w, Some(&TwoStates), p, Some(state)).and_then(|r| get_action_result(r, 1, false));
        assert_eq!(result(&world, 0), Some(2));
        assert_eq!(result(&world, 1), Some(2));
        assert_eq!(result(&world, 2), None);
        assert_eq!(result(&world, -1), None);
    }

    /// An Animations table (worksheet 0) whose `Type` is 1 at row 0, 3 at row 5, 0 at row 6 and 4 at row 7; worksheet 1
    /// gives `Type` 1 at row 9; there is nothing else.
    struct Types;

    impl crate::world::game::Data for Types {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (0, "Type", 0) => Some(1),
                (0, "Type", 5) => Some(3),
                (0, "Type", 6) => Some(0),
                (0, "Type", 7) => Some(4),
                (1, "Type", 9) => Some(1),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// 0x005CA614 `TEST EAX, EAX` / `JBE`: row 0 answers false, though its `Type` has every bit asked.
    #[test]
    fn anim_type_has_flag_0x005ca610_row_0_has_no_flag() {
        assert!(!super::anim_type_has_flag(&Types, 0, 1));
        assert!(!super::anim_type_has_flag(&Types, 0, -1));
    }

    /// 0x005CA63C `CMP AL, 0x1` / `JNZ`: a row with no `Type` cell in worksheet 0 answers false, whatever the mask; a cell
    /// of another worksheet is not asked (`PUSH 0x0` at 0x005CA62D).
    #[test]
    fn anim_type_has_flag_0x005ca610_a_row_with_no_type_answers_false() {
        assert!(!super::anim_type_has_flag(&Types, 8, -1));
        assert!(!super::anim_type_has_flag(&Types, 9, 1));
    }

    /// 0x005CA640..0x005CA64C: `Type & mask` non-zero answers true, one shared bit enough.
    #[test]
    fn anim_type_has_flag_0x005ca610_a_shared_bit_answers_true() {
        assert!(super::anim_type_has_flag(&Types, 5, crate::animation::ANIM_TYPE_LOOPS));
        assert!(super::anim_type_has_flag(&Types, 5, 2));
        assert!(super::anim_type_has_flag(&Types, 7, 6));
        assert!(super::anim_type_has_flag(&Types, 5, -1));
    }

    /// 0x005CA644 `AND` giving 0: no shared bit answers false, `Type` 0 and mask 0 included.
    #[test]
    fn anim_type_has_flag_0x005ca610_no_shared_bit_answers_false() {
        assert!(!super::anim_type_has_flag(&Types, 7, crate::animation::ANIM_TYPE_LOOPS));
        assert!(!super::anim_type_has_flag(&Types, 6, -1));
        assert!(!super::anim_type_has_flag(&Types, 5, 0));
        assert!(!super::anim_type_has_flag(&Types, 5, 4));
    }

    /// `AnimBase::IsAnimationLooping` (0x00A5E940) with no model asks it with [`crate::animation::ANIM_TYPE_LOOPS`]
    /// (0x00A5E9C3): row 0 does not loop though its `Type` has bit 0; row 5 loops, row 7 does not.
    #[test]
    fn anim_type_has_flag_0x005ca610_decides_looping_without_a_model() {
        assert!(!crate::animation::is_animation_looping(&Types, 0, None));
        assert!(crate::animation::is_animation_looping(&Types, 5, None));
        assert!(!crate::animation::is_animation_looping(&Types, 7, None));
    }
}
