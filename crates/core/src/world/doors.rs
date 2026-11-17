//! Placeables' and doors' rules as plain data (issue #392), moved out of the app's world/doors.rs: what the exe decides about a
//! placeable's aim point, whether its walk patch is on the grid, its use spot with no patch, its opacity as a door. Positions
//! are arrays in the game's space (z up). The app reads the install's tables, the walk grid and the scene, calls these and acts on
//! the answer.

use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::state::object::Object;

/// A placeable's aim point, `CCPlaceable` slot 29 (`0x0074D580`, the point `Combat::LineOfSight` `0x0067C750` rays to; DAOLib
/// dev/PLACEABLES.md, "The placeable's aim point"): its place; but with a model whose crust hook 1 has a node (`node`, the
/// node's world translation and w, `ObjectNode::UpdateAndGetWorldTranslation` 0x0055DE20: its world matrix's translation
/// column), that point over its w (`Vector4f::NormalizedW` 0x00452EF0, called at 0x0074D5F1) REPLACES the place, it is not added to it
/// ([`crate::game::combat::attack::line_of_sight::placeable_strike_point`] finds the node).
pub fn aim_point(position: Vec3, node: Option<[f32; 4]>) -> Vec3 {
    match node {
        // `Vector4f::NormalizeW` 0x004D4650 ([`crate::rendering::light::normalize_w`]).
        Some(node) => {
            let [x, y, z, _] = crate::rendering::light::normalize_w(node);
            Vec3::new(x, y, z)
        }
        None => position,
    }
}

/// The test of whether the engine ever puts a placeable of an appearance on the walk grid, over a non-door's physics object's
/// groups mask (`CCPlaceable::ApplyWalkPatch` 0x0074DBA0 does nothing when bit 0 (Items) of +0x6D8 is set and +0x638 (BaseType)
/// is not 1, a door). +0x6D8 is -1 (bit 0 set) from creation; `CCPlaceable::AddToScene` (0x0074F7A0), while it is still -1, with
/// the row's EnableCollisionEvent read and the model's physics object there, sets it to the object's groups mask (PhysicsObject
/// slot 0x50, `PhysicsObject::GetGroupsMask` 0x00839080: the first of its node actors' masks that is not 0, each the OR of its
/// shapes'; dev/PLACEABLES.md) and stamps the state's patch (0x0074F867, no active test: an inactive placeable is stamped then and
/// `SetActive` 0x0074F200 takes it off). A non-door's is changed no more (only a door's state rewrites its shapes' masks,
/// 0x0074D350). So a model whose first actor of any mask has a shape with `MMHShapeCollisionMaskItems` (a corpse, a bone pile, a
/// coin bag) never has its `.pwk` stamped, in any state, and a door always may. A tripwire's posts and an oil barrel are
/// Placeables and Nonwalkable (0x81000004) and stamp (#281). A model with a `.phy` whose shapes' masks are all 0 has a physics
/// object too: `Object::AttachToPhysicsScene` (0x0054E880) makes it unconditionally (the scene's slot 1, stored at +0x1BC) before
/// the nodes' actors, so no actor's mask is other than 0, the mask is 0, and it stamps. A model with no `.phy` has the same empty
/// object, so it stamps. Only a placeable with no model at all (an empty ModelName) is never stamped (`AddToScene` 0x0074F7A0
/// tests the holder's answer for null).
pub fn stamps_with(groups_mask: u32) -> bool {
    groups_mask & 1 == 0
}

/// Whether a placeable is ever put on the walk grid, by what `CCPlaceable::AddToScene` (0x0074F7A0) leaves in +0x6D8:
/// `groups_mask` is its model's physics object's mask (0 for a model with no shapes), none for a placeable with no model.
/// With no model the holder answers null (JZ 0x0074F80E), so the mask stays -1, bit 0 set, and nothing is stamped then
/// or after; with one the mask is taken and [`stamps_with`] tests it. A door passes `ApplyWalkPatch`'s test whatever
/// its mask (BaseType 1, 0x0074DBBB).
pub fn stamps(door: bool, groups_mask: Option<u32>) -> bool {
    door || groups_mask.is_some_and(stamps_with)
}

/// The "to" state that asks for the from state's own cell, its idle (`CMP SI, 0xffff` at 0x00A3BA8A; `ForScript_SetPlaceableState`
/// 0x0074F9D0 passes it at 0x0074FA1F for the new state's idle).
const SAME_STATE: u16 = 0xFFFF;

/// `PlaceableStateTable::GetTransitionAnimation` (0x00A3BA80): the animation of a state controller table's cell [from][to],
/// `cell` reading it from a table of `count` rows. Both states are taken as their 16 bits (`ushort` arguments, the caller's
/// `PUSH EBP` of the whole state), a "to" of 0xFFFF (so -1 too) being the from state itself (0x00A3BA91). Either state not
/// below the count answers nothing (the `JGE`s at 0x00A3BA9C and 0x00A3BAA3), and an animation of 0 is none: the 0 the
/// function returns there, which the caller tests (`TEST EDI, EDI` at 0x0074FA35, `TEST EBX, EBX` at 0x0074FA7F). Any other
/// cell, a negative one too, is returned whole (`MOV EAX, [EDX + ESI*4]` at 0x00A3BAAE).
pub fn get_transition_animation(
    count: i32,
    from: i32,
    to: i32,
    cell: impl FnOnce(i32, i32) -> Option<i32>,
) -> Option<i32> {
    let from = from as u16;
    let to = match to as u16 {
        SAME_STATE => from,
        to => to,
    };
    if i32::from(from) >= count || i32::from(to) >= count {
        return None;
    }
    cell(from.into(), to.into()).filter(|&id| id != 0)
}

/// A state's index into a placeable's patches, none for a negative state; the patch itself is none past the patch count.
pub fn patch_index(state: i32) -> Option<usize> {
    usize::try_from(state).ok()
}

/// A placeable's facing as a direction on the ground: GetFacing's degrees, 0 along +y turned as the models are.
pub fn facing_direction(degrees: f32) -> Vec2 {
    Vec3::from_angle(degrees).xy() // `Vector3::FromAngle` 0x004EAE30
}

/// What a detected-trap check of a placeable does to the walk grid's count: made when the trap is detected and the grid has not
/// applied that value of the flag, lifted when it is undetected and the grid has (`ForScript_SetTrapDetected` acts on a change alone, 0x0074FBDC)
/// (`CCPlaceable::ForScript_SetTrapDetected` 0x0074FBD0 -> 0x0074E5E0 / 0x0074E640 -> `StampPlaceablePatch` 0x00A46E60;
/// SETTRAPDETECTED 0x0065A740 calls it with force 0). A grid read again has none, so a detected trap is counted anew: slot 86
/// (`CCPlaceable::RestoreState` 0x007500D0, `ForScript_SetTrapDetected(+0x5EC, 1)`) re-applies the flag with force 1: it runs on each
/// object made from a template (`CreateObjectFromTemplate` 0x0068631A, `LoadCreatureFromTemplate` 0x0069D87B) and on every object of
/// each area as the areas are restored (`CCArea::RestoreStateOnObjects` 0x0067C0D0, slot 0x158 at 0x0067C120, from
/// `CSAreaList::RestoreStateOnAreas` 0x006FA660 by `CCModule::OnGameLoaded` and the load's area swap 0x006C8DBB). Only a placeable with an appearance (above 0) is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrapStep {
    Count,
    Lift,
    Nothing,
}

/// The step for a placeable: its `trap_detected` state, the value the grid last applied (0 for none), its appearance. A
/// flag changed from one value other than 0 to another is counted again (0x0074FBDF compares the whole int).
pub fn trap_step(detected: i32, applied: i32, appearance: i32) -> TrapStep {
    if detected == applied {
        TrapStep::Nothing
    } else if detected == 0 {
        TrapStep::Lift
    } else if appearance > 0 {
        TrapStep::Count
    } else {
        TrapStep::Nothing
    }
}

/// Whether a placeable's walk patch is taken out for being dead: `CCPlaceable::SetCurrentHealth` (0x0074E8E0, slot 73) with
/// health at or below 0 and a type that IS removed when dead (`IsRemovedWhenDead` 0x0074D1B0, `RemoveWhenDead`) takes the
/// state's patch out (`ApplyWalkPatch` 0x0074DBA0, flag 1) and its collision off; a type that stays keeps its patch. A dead
/// one of the removed kind is not stamped again either: ApplyWalkPatch returns at once for health below 1 and that type.
/// The engine acts on the call; here the state's health stands for it, as the exe tests it: the health (+0x66C), which the
/// constructor sets to 0 (`InitFields` 0x0074EEC4, DAOLib dev/PLACEABLES.md) and the template's or the instance's Health
/// replaces, below 1. `Placeable_HandleSpawned` (placeable_h.nss) raises only the maximum (`SetMaxHealth` leaves the health), so
/// a placeable of a removed-when-dead type whose health is 0 is never stamped.
pub fn patch_lost_dead(o: &Object, removed_when_dead: impl FnOnce() -> bool) -> bool {
    o.state.get("health").copied().unwrap_or(0) < 1 && removed_when_dead()
}

/// The stamp a placeable's walk patch should have on the grid now, none where it should have none. `CCPlaceable::SetActive`
/// (0x0074F200) runs `CCObject::SetActive` (0x00698CD0), then `ApplyWalkPatch` (0x0074DBA0) for the current state (+0x658)
/// with remove = !active: an active placeable has its state's patch at its place (+0x120) and facing (+0x130), an inactive one
/// none. ApplyWalkPatch stamps nothing for a dead placeable of a type removed when dead (0x0074DBC3, [`patch_lost_dead`]),
/// and `SetCurrentHealth` (0x0074E8E0) takes such a placeable's patch out. The active byte (+0x2C5) is read, not `IsActive`:
/// a deactivation with an animation keeps the byte set until the clip ends and SetActive(0) is called. The host stamps and
/// lifts the patch to match the answer. It also tests whether the appearance stamps at all ([`stamps_with`]) and whether the
/// state has a patch ([`patch_index`]). A placeable in no area has none: `CCPlaceable::RemoveFromArea` (0x00750A60, its class's
/// slot 0xFC, which `CCObject::SetLocation` 0x00696F90 calls) takes the current state's patch out of the area it leaves
/// (`ApplyWalkPatch(+0x658, 1)` at 0x00750AB9) before `CCObject::RemoveFromArea` (0x00697060) leaves it in none.
pub fn walk_patch_stamp(
    o: &Object,
    removed_when_dead: impl FnOnce() -> bool,
) -> Option<crate::ai::pathfinding::placeable_patch::PlaceableStamp> {
    let in_area = o.area != crate::scripting::value::OBJECT_INVALID;
    (in_area && o.active && !patch_lost_dead(o, removed_when_dead)).then(|| {
        crate::ai::pathfinding::placeable_patch::PlaceableStamp {
            appearance: o.appearance,
            state: o
                .state
                .get(crate::world::objects::PLACEABLE_STATE)
                .copied()
                .unwrap_or(0),
            at: Vec2::new(o.position.x, o.position.y),
            facing: facing_direction(o.facing()),
        }
    })
}

/// The radius of the circle a placeable with no patch for its state has for the rectangle, 4 times the user's PersonalSpace (read at
/// 0x0074F240).
pub fn no_patch_radius(personal_space: f32) -> f32 {
    4.0 * personal_space
}

/// A body bag's keys in its `Object.state`: the appearance of the creature it holds (`CCPlaceable` +0x668, cached by
/// `CacheBodyBagAppearanceType` 0x0074CB30).
pub const BODY_BAG_APPEARANCE: &str = "body_bag_appearance";

/// `CCPlaceable::CacheBodyBagAppearanceType` (0x0074CB30): the first time it is asked (the cache, +0x668, at 0), the appearance row of
/// a creature is kept, its word (+0x58 of its +0x7B0 record, 0x0074CB5B): the one the asker passes (the decay step's
/// `GetBodyBagModelName(bag, creature)`, 0x00752764), else the one the bag holds (+0x664, `GetCreatureById`, 0x0074CB43); none
/// gives 0, which is kept too (0x0074CB5E to 0x0074CB67). Asked again, it keeps what it has unless that is 0. One cache for the
/// model's name (`GetBodyBagModelName` 0x0074CB80) and the use radius (`GetBodyBagPersonalSpace` 0x0074CC30).
pub fn cache_body_bag_appearance_type(world: &mut crate::world::World, bag: u32, creature: Option<u32>) {
    let Some(b) = world.get(bag) else { return };
    if b.state.get(BODY_BAG_APPEARANCE).copied().unwrap_or(0) != 0 {
        return;
    }
    let appearance = creature
        .or_else(|| b.state.get("body_bag_of").map(|&id| id as u32))
        .and_then(|id| world.get(id))
        .filter(|c| c.kind == crate::world::state::object::ObjectType::Creature)
        // The appearance record's word (+0x58) stored as a word (`MOV DX, word ptr [ECX + 0x58]` at 0x0074CB61).
        .map_or(0, |c| i32::from(c.appearance as u16));
    if let Some(b) = world.get_mut(bag) {
        b.state.insert(BODY_BAG_APPEARANCE, appearance);
    }
}

/// `CCPlaceable::GetBodyBagModelName` (0x0074CB80): the cache asked with `creature` ([`cache_body_bag_appearance_type`]), then
/// apr_base's `CorpseModel` of that row (column hash 0xCE39BFCD), or `PLC_BonePile_01_0` where it is empty or there is none.
pub fn get_body_bag_model_name(
    world: &mut crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    bag: u32,
    creature: Option<u32>,
) -> String {
    cache_body_bag_appearance_type(world, bag, creature);
    let appearance = world
        .get(bag)
        .and_then(|b| b.state.get(BODY_BAG_APPEARANCE).copied())
        .unwrap_or(0);
    data.and_then(|d| d.m2da_string(crate::TABLE_APPEARANCE, "CorpseModel", appearance, ""))
        .filter(|m| !m.is_empty())
        .unwrap_or_else(|| BONE_PILE_MODEL.to_owned())
}

/// The model a body bag takes where its creature's appearance names none (`GetBodyBagModelName` 0x0074CB80).
pub const BONE_PILE_MODEL: &str = "PLC_BonePile_01_0";

/// The slack `MeleeRingSpot` (0x0074F240) adds to a body bag's circle (`s_useSpotExtraRadius`, 0x00C0CBC4, 5.0 in the image).
const USE_SPOT_EXTRA_RADIUS: f32 = 5.0;

/// `CCPlaceable::GetBodyBagPersonalSpace` (0x0074CC30): the held creature's PerSpace, apr_base's cell (worksheet 2) at the cached
/// appearance row (`FindTable(2)`, slot 0x24 with the hash 0xB04DB298). The out-float starts at 0.0 (`FLDZ`, 0x0074CC4D) and the
/// lookup writes it only on a hit, so a missing row, cell or table gives 0.0, not the 0.6 [`crate::game::combat::attack::reach::per_space_of`] falls back to
/// for a creature's own personal space.
pub fn get_body_bag_personal_space(data: Option<&dyn crate::world::game::Data>, appearance: i32) -> f32 {
    data.and_then(|d| d.m2da_float(crate::TABLE_APPEARANCE, "PerSpace", appearance, ""))
        .unwrap_or(0.0)
}

/// The radius of that circle for a body bag with its creature (+0x664 not -1): the creature's PerSpace (`GetBodyBagPersonalSpace`
/// 0x0074CC30, apr_base by the cached appearance) + 0.5 + the slack + the user's PersonalSpace, in place of 4 times the latter.
pub fn body_bag_radius(bag_space: f32, personal_space: f32) -> f32 {
    bag_space + 0.5 + USE_SPOT_EXTRA_RADIUS + personal_space
}

/// The radius of the circle `MeleeRingSpot` (0x0074F240) makes about a placeable its patch gives no spot for
/// (0x0074F2F9..0x0074F324, [`crate::ai::pathfinding::UseRing::circle`]): a body bag holding its creature (+0x664 not -1)
/// has [`body_bag_radius`] of the creature's PerSpace by the appearance it cached (`GetBodyBagPersonalSpace` 0x0074CC30 at
/// 0x0074F305), any other placeable [`no_patch_radius`].
pub fn use_circle_radius(
    data: Option<&dyn crate::world::game::Data>,
    target: &crate::world::state::object::Object,
    personal_space: f32,
) -> f32 {
    match target.state.get("body_bag_of") {
        Some(_) => {
            let appearance = target.state.get(BODY_BAG_APPEARANCE).copied().unwrap_or(0);
            body_bag_radius(get_body_bag_personal_space(data, appearance), personal_space)
        }
        None => no_patch_radius(personal_space),
    }
}

/// An open door's opacity, the model's alpha 0x0074E850 gives it (GOG 1.05; DAOLib dev/PLACEABLES.md): only for a
/// placeable whose BaseType (+0x638) is 1, 1.0 while its state blocks (`DoorBlocks`, 0x0074BCC0) and 0.6 (0x00C0CBC8)
/// when it does not, unless the game mode is 4 or 5 (a conversation or a cutscene: 0x006403F0 hands it the mode's own
/// test as the argument and applies it to every placeable as one begins or ends), when it is 1.0. The slot called
/// (+0x5C of the object's +0x70 vtable, 0x00B1BF5C) is `SEffectsHolder::SetFadeScale` (0x00699F60), the object's own fade scale
/// that an alpha effect also sets ([`crate::world::state::object::Object::fade_scale`]): one field, so each write replaces the other's, as in the
/// exe ([`set_door_fade_scale`]). The game's own draw of Redcliffe's open gate (state 2) is a
/// blended Prop1 with mml_fOpacityMultiplier 0.6, and 1.0 opaque with the gate shut (Eluvian's frame_capture, 2026-10-24).
pub const OPEN_DOOR_ALPHA: f32 = 0.6;

/// What `CCPlaceable::UpdateDoorCollision` (0x0074E850) stores through slot 0x5C into the door's fade scale: [`OPEN_DOOR_ALPHA`] while
/// it is drawn open ([`door_open`]), else 1.0. It runs on a state change, on activation and as a conversation or cutscene begins or ends;
/// the host calls it then, and an alpha effect applied or removed since is overwritten (the effects manager writes the same field).
/// The model's opacity is the object's fade (`CCObject::UpdateFade` 0x00695A90, applied by `ApplyFade` 0x00695060) times this one scale.
pub fn set_door_fade_scale(o: &mut Object, open: bool) {
    o.fade_scale = if open { OPEN_DOOR_ALPHA } else { 1.0 };
}

/// Whether a door is drawn open (translucent): a door that does not block, outside a conversation or cutscene (`scene_on`).
/// `blocks` is the state's `DoorBlocks` of an active door (an inactive door does not block).
pub fn door_open(door: bool, blocks: bool, scene_on: bool) -> bool {
    door && !blocks && !scene_on
}

/// When the host stores a door's fade scale ([`set_door_fade_scale`]): as its open alpha changes ([`door_open`]), and for
/// every door as a conversation or a cutscene begins or ends, `GameModeController::ShowRoofsForScene` (0x006403F0) calling
/// `UpdateDoorCollision` (0x0074E850) on each placeable of the area. Its argument is the game mode's own test with
/// `restore` (0x0064045B-0x0064046E), so as the scene begins (mode 4 or 5, 0) the door is opaque, and as it ends (1) it
/// is drawn by its state: what [`door_open`] gives with the scene's flag. The write replaces an alpha effect left since.
#[derive(Clone, Debug, Default)]
pub struct DoorFadeWrites {
    given: std::collections::HashMap<u32, bool>,
    in_scene: bool,
}

impl DoorFadeWrites {
    /// The frame's scene flag (a conversation or a cutscene on): as it changes every door is due a write.
    pub fn scene(&mut self, on: bool) {
        if std::mem::replace(&mut self.in_scene, on) != on {
            self.given.clear();
        }
    }

    /// The door `o`, drawn open or not: its fade scale stored when due.
    pub fn door(&mut self, o: &mut Object, open: bool) {
        if self.given.insert(o.id, open) != Some(open) {
            set_door_fade_scale(o, open);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::state::object::ObjectType;

    /// A table of three states whose cell [from][to] is 10 * from + to + 1, with [2][2] 0 and [1][0] -5.
    fn cell(from: i32, to: i32) -> Option<i32> {
        match (from, to) {
            (2, 2) => Some(0),
            (1, 0) => Some(-5),
            (0..3, 0..3) => Some(10 * from + to + 1),
            _ => None,
        }
    }

    /// 0x00A3BAAE: both states in the table give cell [from][to].
    #[test]
    fn get_transition_animation_0x00a3ba80_answers_the_cell_from_to() {
        assert_eq!(get_transition_animation(3, 0, 1, cell), Some(2));
        assert_eq!(get_transition_animation(3, 1, 2, cell), Some(13));
        assert_eq!(get_transition_animation(3, 2, 0, cell), Some(21));
        assert_eq!(get_transition_animation(3, 1, 1, cell), Some(12));
    }

    /// 0x00A3BA8A: a to of 0xFFFF, and so -1, is the from state itself, its idle [from][from].
    #[test]
    fn get_transition_animation_0x00a3ba80_a_to_of_0xffff_is_the_from_state() {
        assert_eq!(get_transition_animation(3, 1, i32::from(SAME_STATE), cell), Some(12));
        assert_eq!(get_transition_animation(3, 0, -1, cell), Some(1));
        assert_eq!(get_transition_animation(3, 2, -1, cell), None);
    }

    /// 0x00A3BA9A: a from not below the row count answers nothing.
    #[test]
    fn get_transition_animation_0x00a3ba80_a_from_past_the_table_answers_nothing() {
        assert_eq!(get_transition_animation(3, 3, 0, cell), None);
        assert_eq!(get_transition_animation(2, 2, 0, cell), None);
        assert_eq!(get_transition_animation(3, 2, 0, cell), Some(21));
    }

    /// 0x00A3BAA1: a to not below the row count answers nothing; the from given for a to of 0xFFFF is tested too.
    #[test]
    fn get_transition_animation_0x00a3ba80_a_to_past_the_table_answers_nothing() {
        assert_eq!(get_transition_animation(3, 0, 3, cell), None);
        assert_eq!(get_transition_animation(2, 0, 2, cell), None);
        assert_eq!(get_transition_animation(2, 1, -1, cell), Some(12));
        assert_eq!(get_transition_animation(1, 1, -1, cell), None);
    }

    /// The ushort arguments (MOVZX at 0x00A3BA97 and 0x00A3BA9E): a state's 16 bits, so 0x10001 is 1 and a from of -1 is
    /// 0xFFFF, past the table.
    #[test]
    fn get_transition_animation_0x00a3ba80_takes_each_states_16_bits() {
        assert_eq!(get_transition_animation(3, 0x1_0000, 0x1_0001, cell), Some(2));
        assert_eq!(get_transition_animation(3, 0x1_0002, 0, cell), Some(21));
        assert_eq!(get_transition_animation(3, -1, 0, cell), None);
        assert_eq!(get_transition_animation(i32::MAX, -1, 0, |_, _| Some(7)), Some(7));
    }

    /// 0x00A3BAB5 and the caller's tests at 0x0074FA35 / 0x0074FA7F: a cell of 0 is no animation; a negative one is
    /// answered whole.
    #[test]
    fn get_transition_animation_0x00a3ba80_a_cell_of_0_is_none_and_a_negative_one_is_kept() {
        assert_eq!(get_transition_animation(3, 2, 2, cell), None);
        assert_eq!(get_transition_animation(3, 2, -1, cell), None);
        assert_eq!(get_transition_animation(3, 1, 0, cell), Some(-5));
    }

    /// A placeable at 0 health whose type is removed when dead loses its patch (SetCurrentHealth 0x0074E8E0 over
    /// IsRemovedWhenDead); one whose type stays, one alive, and one alive keep it.
    #[test]
    fn a_dead_placeable_removed_when_dead_loses_its_patch() {
        let mut world = crate::world::World::default();
        let id = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
        let o = world.get_mut(id).unwrap();
        o.state.insert("health", 0);
        assert!(patch_lost_dead(world.get(id).unwrap(), || true));
        assert!(!patch_lost_dead(world.get(id).unwrap(), || false));
        world.get_mut(id).unwrap().state.insert("health", 4);
        assert!(!patch_lost_dead(world.get(id).unwrap(), || true));
        // A health the template did not give is the constructor's 0 (0x0074EEC4): the patch of such a type is never stamped.
        world.get_mut(id).unwrap().state.remove("health");
        assert!(patch_lost_dead(world.get(id).unwrap(), || true));
    }

    /// `StampTrapPatch` (0x0074E5E0) takes the patch for the placeable's current state (+0x658 indexes the list at +0x690),
    /// and none when the state is not below the patch count (+0x694, JNC at 0x0074E5ED). A negative state, read
    /// unsigned by the MOVZX, is past any count too.
    #[test]
    fn stamp_trap_patch_0x0074e5e0_takes_the_current_states_patch_and_none_past_the_count() {
        let patches = ["closed", "open"];
        let patch_of = |state: i32| patch_index(state).and_then(|i| patches.get(i).copied());
        assert_eq!(patch_of(0), Some("closed"));
        assert_eq!(patch_of(1), Some("open"));
        assert_eq!(patch_of(2), None);
        assert_eq!(patch_of(-1), None);
    }

    #[test]
    fn the_aim_point_is_the_node_in_place_of_the_position() {
        assert_eq!(aim_point(Vec3::new(10.0, 20.0, 1.0), None), Vec3::new(10.0, 20.0, 1.0));
        assert_eq!(
            aim_point(Vec3::new(10.0, 20.0, 1.0), Some([1.0, 2.0, 0.5, 1.0])),
            Vec3::new(1.0, 2.0, 0.5)
        );
        assert_eq!(
            aim_point(Vec3::new(10.0, 20.0, 1.0), Some([2.0, 4.0, 1.0, 2.0])),
            Vec3::new(1.0, 2.0, 0.5)
        );
    }

    /// A placeable at (3, 4) in state 2, alive (health 5), active or not as asked.
    fn placeable(world: &mut crate::world::World, active: bool) -> u32 {
        let id = world.add(ObjectType::Placeable, "p", "p", 0, Vec3::new(3.0, 4.0, 1.0));
        let o = world.get_mut(id).unwrap();
        o.appearance = 9;
        o.state.insert(crate::world::objects::PLACEABLE_STATE, 2);
        o.state.insert("health", 5);
        world.set_active(id, active);
        id
    }

    /// `CCPlaceable::SetActive` (0x0074F200) runs `CCObject::SetActive` (0x00698CD0) first: the active byte is written and a
    /// pending deactivation cleared, so the placeable answers IsActive as asked, and its patch follows the byte.
    #[test]
    fn set_active_0x0074f200_sets_the_objects_activity_first() {
        let mut world = crate::world::World::default();
        let id = placeable(&mut world, false);
        world.get_mut(id).unwrap().deactivating = true;
        world.set_active(id, true);
        let o = world.get(id).unwrap();
        assert!(o.is_active() && !o.deactivating);
        assert!(walk_patch_stamp(o, || true).is_some());
        world.set_active(id, false);
        let o = world.get(id).unwrap();
        assert!(!o.is_active());
        assert!(walk_patch_stamp(o, || true).is_none());
    }

    /// `CCPlaceable::SetActive(1)` (0x0074F200): ApplyWalkPatch(+0x658, 0) at 0x0074F21E stamps the current state's patch at
    /// the placeable's place (+0x120) and facing (+0x130).
    #[test]
    fn set_active_0x0074f200_activating_stamps_the_states_patch_where_it_stands() {
        let mut world = crate::world::World::default();
        let id = placeable(&mut world, true);
        let o = world.get(id).unwrap();
        let stamp = walk_patch_stamp(o, || false).unwrap();
        assert_eq!((stamp.appearance, stamp.state), (9, 2));
        assert_eq!(stamp.at, Vec2::new(3.0, 4.0));
        assert_eq!(stamp.facing, facing_direction(o.facing()));
    }

    /// `CCPlaceable::SetActive(0)` (0x0074F200): ApplyWalkPatch(+0x658, 1) at 0x0074F234 takes the patch out: an inactive
    /// placeable has none on the grid.
    #[test]
    fn set_active_0x0074f200_deactivating_takes_the_patch_out() {
        let mut world = crate::world::World::default();
        let id = placeable(&mut world, true);
        assert!(walk_patch_stamp(world.get(id).unwrap(), || false).is_some());
        world.set_active(id, false);
        assert_eq!(walk_patch_stamp(world.get(id).unwrap(), || false), None);
    }

    /// `CCPlaceable::SetActive` (0x0074F200) reads the state as it is now (MOVZX +0x658 at 0x0074F212): one whose state
    /// changed while it was inactive stamps the new state's patch when activated.
    #[test]
    fn set_active_0x0074f200_stamps_the_state_it_has_now() {
        let mut world = crate::world::World::default();
        let id = placeable(&mut world, true);
        assert_eq!(
            walk_patch_stamp(world.get(id).unwrap(), || false).map(|s| s.state),
            Some(2)
        );
        world.set_active(id, false);
        world
            .get_mut(id)
            .unwrap()
            .state
            .insert(crate::world::objects::PLACEABLE_STATE, 1);
        world.set_active(id, true);
        assert_eq!(
            walk_patch_stamp(world.get(id).unwrap(), || false).map(|s| s.state),
            Some(1)
        );
    }

    /// `CCPlaceable::SetActive(1)` (0x0074F200) through ApplyWalkPatch's guard (0x0074DBC3-0x0074DBD3): a dead placeable
    /// (health below 1) of a type removed when dead stamps nothing; one of a type that stays is stamped.
    #[test]
    fn set_active_0x0074f200_stamps_no_dead_placeable_of_a_removed_type() {
        let mut world = crate::world::World::default();
        let id = placeable(&mut world, true);
        world.get_mut(id).unwrap().state.insert("health", 0);
        assert_eq!(walk_patch_stamp(world.get(id).unwrap(), || true), None);
        assert!(walk_patch_stamp(world.get(id).unwrap(), || false).is_some());
        world.get_mut(id).unwrap().state.insert("health", 1);
        assert!(walk_patch_stamp(world.get(id).unwrap(), || true).is_some());
    }

    /// An active, living placeable at (3, 4) in state 2, in an area of its own; the area's id is returned with it.
    fn placeable_in_area(world: &mut crate::world::World) -> (u32, u32) {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let id = world.add(ObjectType::Placeable, "p", "p", area, Vec3::new(3.0, 4.0, 1.0));
        let o = world.get_mut(id).unwrap();
        o.appearance = 9;
        o.state.insert(crate::world::objects::PLACEABLE_STATE, 2);
        o.state.insert("health", 5);
        world.set_active(id, true);
        (id, area)
    }

    /// SetLocation (0x00696F90) with `area` and `mode`, which takes the object out of its area through its class's slot 0xFC.
    fn set_location(world: &mut crate::world::World, id: u32, area: u32, mode: i32) {
        crate::game::commands::script_commands::set_location(
            &mut crate::scripting::commands::Functions::new(world),
            id,
            area,
            Vec3::new(3.0, 4.0, 1.0),
            mode,
        );
    }

    /// `CCPlaceable::RemoveFromArea` (0x00750A60): a placeable taken out of the area it is in has its patch taken off that
    /// area's grid (`ApplyWalkPatch(+0x658, 1)` at 0x00750AB9).
    #[test]
    fn remove_from_area_0x00750a60_takes_the_placeables_patch_out() {
        let mut world = crate::world::World::default();
        let (id, _) = placeable_in_area(&mut world);
        assert!(walk_patch_stamp(world.get(id).unwrap(), || false).is_some());
        set_location(
            &mut world,
            id,
            crate::scripting::value::OBJECT_INVALID,
            crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(walk_patch_stamp(world.get(id).unwrap(), || false), None);
    }

    /// `CCPlaceable::RemoveFromArea` (0x00750A60): the patch it deals with is the current state's (+0x658, read at 0x00750AAD),
    /// a state set after the placeable was put down included.
    #[test]
    fn remove_from_area_0x00750a60_deals_with_the_current_states_patch() {
        let mut world = crate::world::World::default();
        let (id, _) = placeable_in_area(&mut world);
        world
            .get_mut(id)
            .unwrap()
            .state
            .insert(crate::world::objects::PLACEABLE_STATE, 3);
        assert_eq!(
            walk_patch_stamp(world.get(id).unwrap(), || false).map(|s| s.state),
            Some(3)
        );
        set_location(
            &mut world,
            id,
            crate::scripting::value::OBJECT_INVALID,
            crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(walk_patch_stamp(world.get(id).unwrap(), || false), None);
    }

    /// `CCPlaceable::RemoveFromArea` (0x00750A60): only the area's being there guards the lift (`JZ` at 0x00750A6E): a
    /// placeable still active and alive, of a type that stays when dead, has no patch once out of its area.
    #[test]
    fn remove_from_area_0x00750a60_lifts_an_active_living_placeables_patch() {
        let mut world = crate::world::World::default();
        let (id, _) = placeable_in_area(&mut world);
        set_location(
            &mut world,
            id,
            crate::scripting::value::OBJECT_INVALID,
            crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
        );
        let o = world.get(id).unwrap();
        assert!(o.active);
        assert_eq!(o.state.get("health").copied(), Some(5));
        assert_eq!(walk_patch_stamp(o, || false), None);
    }

    /// `CCPlaceable::RemoveFromArea` (0x00750A60) ends in `CCObject::RemoveFromArea` (`JMP 0x00697060` at 0x00750AD6), which
    /// leaves the placeable in no area.
    #[test]
    fn remove_from_area_0x00750a60_leaves_the_placeable_in_no_area() {
        let mut world = crate::world::World::default();
        let (id, _) = placeable_in_area(&mut world);
        set_location(
            &mut world,
            id,
            crate::scripting::value::OBJECT_INVALID,
            crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(world.get(id).unwrap().area, crate::scripting::value::OBJECT_INVALID);
    }

    /// `CCPlaceable::RemoveFromArea` (0x00750A60) with no area (`CCObject::Area` null, `JZ` at 0x00750A6E): nothing of the
    /// area's is done; the placeable stays in none, with no patch.
    #[test]
    fn remove_from_area_0x00750a60_leaves_a_placeable_in_no_area_as_it_is() {
        let mut world = crate::world::World::default();
        let (id, _) = placeable_in_area(&mut world);
        world.get_mut(id).unwrap().area = crate::scripting::value::OBJECT_INVALID;
        set_location(
            &mut world,
            id,
            crate::scripting::value::OBJECT_INVALID,
            crate::game::commands::script_commands::SET_LOCATION_MODE_MOVE,
        );
        let o = world.get(id).unwrap();
        assert_eq!(o.area, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(walk_patch_stamp(o, || false), None);
    }

    /// SetLocation mode 1 in the placeable's own area: `CCPlaceable::RemoveFromArea` (0x00750A60) lifts the patch and the add
    /// (0x00750B10, `ApplyWalkPatch(+0x658, 0)`) stamps it again, at the place given.
    #[test]
    fn remove_from_area_0x00750a60_then_the_add_stamps_the_patch_again() {
        let mut world = crate::world::World::default();
        let (id, area) = placeable_in_area(&mut world);
        set_location(
            &mut world,
            id,
            area,
            crate::game::commands::script_commands::SET_LOCATION_MODE_READD,
        );
        let o = world.get(id).unwrap();
        assert_eq!(o.area, area);
        let stamp = walk_patch_stamp(o, || false).unwrap();
        assert_eq!((stamp.state, stamp.at), (2, Vec2::new(3.0, 4.0)));
    }

    /// `CCPlaceable::SetActive(1)` (0x0074F200) through ApplyWalkPatch's guard (0x0074DBB3-0x0074DBC1): bit 0 (Items) of a
    /// non-door's groups mask keeps it off the grid.
    #[test]
    fn an_items_shape_keeps_a_placeable_off_the_grid() {
        assert!(stamps_with(0x8100_0004));
        assert!(stamps_with(0));
        assert!(!stamps_with(0x8100_0005));
    }

    /// A body bag is used from its creature's size out (0x0074F240), a patchless placeable from 4 times the user's: a large corpse
    /// is not walked into, a small one's circle still reaches past the slack.
    #[test]
    fn a_body_bags_use_circle_grows_with_its_creature() {
        assert!(body_bag_radius(1.0, 0.35) > body_bag_radius(0.3, 0.35));
        assert!(body_bag_radius(0.3, 0.35) > no_patch_radius(0.35));
    }

    /// `MeleeRingSpot`'s circle (0x0074F2F9..0x0074F324): a body bag holding its creature (+0x664 not -1) takes the creature's
    /// PerSpace (`GetBodyBagPersonalSpace` 0x0074CC30: 0 where no table answers) + 0.5 + the slack + the user's PersonalSpace;
    /// any other placeable 4 PersonalSpaces.
    #[test]
    fn use_circle_radius_0x0074f240_a_body_bags_circle_and_any_others() {
        let mut world = crate::world::World::default();
        let id = placeable(&mut world, true);
        assert_eq!(
            use_circle_radius(None, world.get(id).unwrap(), 0.5),
            no_patch_radius(0.5)
        );
        world.get_mut(id).unwrap().state.insert("body_bag_of", 7);
        assert_eq!(
            use_circle_radius(None, world.get(id).unwrap(), 0.5),
            body_bag_radius(0.0, 0.5)
        );
    }

    #[test]
    fn a_detected_trap_is_counted_once_and_lifted_when_undetected() {
        /// Fixture: a placeable's appearance, any above 0.
        const APPEARANCE: i32 = 90;
        /// Fixture: no appearance.
        const NONE: i32 = 0;
        assert_eq!(trap_step(1, 0, APPEARANCE), TrapStep::Count);
        assert_eq!(trap_step(1, 1, APPEARANCE), TrapStep::Nothing);
        assert_eq!(trap_step(1, 0, NONE), TrapStep::Nothing);
        assert_eq!(trap_step(0, 1, APPEARANCE), TrapStep::Lift);
        assert_eq!(trap_step(0, 0, APPEARANCE), TrapStep::Nothing);
        // 0x0074FBDF compares the whole int: another value other than 0 is counted again.
        assert_eq!(trap_step(3, 1, APPEARANCE), TrapStep::Count);
    }

    #[test]
    fn facing_zero_is_along_plus_y() {
        let Vec2 { x, y } = facing_direction(0.0);
        assert!(x.abs() < 1e-6 && (y - 1.0).abs() < 1e-6);
    }

    /// Fixture: a fade an alpha effect left on a door.
    const EFFECT_FADE: f32 = 0.25;

    /// A door in a world of its own, its fade scale left by an alpha effect.
    fn door_with_effect() -> (crate::world::World, u32) {
        let mut world = crate::world::World::default();
        let id = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::ZERO);
        world.get_mut(id).unwrap().fade_scale = EFFECT_FADE;
        (world, id)
    }

    /// `ShowRoofsForScene` (0x0064045B-0x0064046E, 0x0074E880-0x0074E8B3): as a scene begins (argument 0, mode 4 or 5) a
    /// door that does not block is opaque; as it ends (argument 1) it is drawn open; one that blocks is opaque both times.
    #[test]
    fn show_roofs_for_scene_makes_doors_opaque_in_the_scene_and_open_after() {
        let (mut world, id) = door_with_effect();
        let mut writes = DoorFadeWrites::default();
        writes.scene(true);
        writes.door(world.get_mut(id).unwrap(), door_open(true, false, true));
        assert_eq!(world.get(id).unwrap().fade_scale, 1.0);
        writes.scene(false);
        writes.door(world.get_mut(id).unwrap(), door_open(true, false, false));
        assert_eq!(world.get(id).unwrap().fade_scale, OPEN_DOOR_ALPHA);
        for on in [true, false] {
            let (mut world, id) = door_with_effect();
            let mut writes = DoorFadeWrites::default();
            writes.scene(on);
            writes.door(world.get_mut(id).unwrap(), door_open(true, true, on));
            assert_eq!(world.get(id).unwrap().fade_scale, 1.0);
        }
    }

    /// Every door is written again at each scene edge, its alpha unchanged or not, over an alpha effect left since; with no
    /// edge and no change nothing is written.
    #[test]
    fn show_roofs_for_scene_rewrites_every_door_over_an_alpha_effect() {
        let (mut world, id) = door_with_effect();
        let mut writes = DoorFadeWrites::default();
        writes.door(world.get_mut(id).unwrap(), false);
        assert_eq!(world.get(id).unwrap().fade_scale, 1.0);
        world.get_mut(id).unwrap().fade_scale = EFFECT_FADE;
        writes.scene(false);
        writes.door(world.get_mut(id).unwrap(), false);
        assert_eq!(world.get(id).unwrap().fade_scale, EFFECT_FADE);
        writes.scene(true);
        writes.door(world.get_mut(id).unwrap(), false);
        assert_eq!(world.get(id).unwrap().fade_scale, 1.0);
        world.get_mut(id).unwrap().fade_scale = EFFECT_FADE;
        writes.scene(false);
        writes.door(world.get_mut(id).unwrap(), false);
        assert_eq!(world.get(id).unwrap().fade_scale, 1.0);
    }

    /// `UpdateDoorCollision` (0x0074E854) acts on BaseType 1 alone: a placeable that is not a door is never drawn open.
    #[test]
    fn show_roofs_for_scene_leaves_a_placeable_not_a_door_shut() {
        for on in [true, false] {
            assert!(!door_open(false, false, on));
        }
    }

    /// `CCPlaceable::AddToScene` (0x0074F7A0): with the mask still -1 it becomes the physics object's (slot 0x50 at
    /// 0x0074F853, stored at 0x0074F861) and `ApplyWalkPatch(+0x658, 0)` runs (CALL 0x0074F867): under a mask that stamps,
    /// the current state's patch goes on at the placeable's place (+0x120) and facing (+0x130).
    #[test]
    fn add_to_scene_0x0074f7a0_stamps_the_current_states_patch_under_the_mask_taken() {
        /// Fixture: a tripwire post's groups mask, Placeables and Nonwalkable.
        const TAKEN: u32 = 0x8100_0004;
        let mut world = crate::world::World::default();
        let id = placeable(&mut world, true);
        let o = world.get(id).unwrap();
        assert!(stamps_with(TAKEN));
        let stamp = walk_patch_stamp(o, || false).expect("stamped");
        assert_eq!((stamp.appearance, stamp.state), (9, 2));
        assert_eq!(stamp.at, Vec2::new(3.0, 4.0));
        assert_eq!(stamp.facing, facing_direction(o.facing()));
    }

    /// 0x0074F7A0 through `ApplyWalkPatch`'s test of the mask just stored (0x0074DBB3, bit 0, Items): a mask without the bit
    /// stamps, the empty mask of a model with no shapes too; one with it never does, whatever else it holds. The -1 a
    /// placeable has before its first add has the bit.
    #[test]
    fn add_to_scene_0x0074f7a0_stamps_by_the_items_bit_of_the_mask_taken() {
        assert!(stamps_with(0x8100_0004));
        assert!(stamps_with(0));
        assert!(!stamps_with(1));
        assert!(!stamps_with(0x8100_0005));
        assert!(!stamps_with(u32::MAX));
    }

    /// 0x0074F7A0 with the mask taken already (+0x6D8 not -1: the CMPs at 0x0074F7F8 and 0x0074F843) stamps nothing more:
    /// a placeable whose patch is on the grid as it stands is due no second stamp, and the grid's cells stay as the
    /// first left them.
    #[test]
    fn add_to_scene_0x0074f7a0_stamps_once_only() {
        use crate::ai::pathfinding::grid::WalkGrid;
        use crate::ai::pathfinding::placeable_patch::WalkPatch;
        let mut world = crate::world::World::default();
        let id = placeable(&mut world, true);
        let patch = WalkPatch {
            columns: 1,
            rows: 1,
            cell: 0.5,
            base: Vec2::ZERO,
            padding: 0.25,
            cells: vec![1],
        };
        let mut grid = WalkGrid::test_grid(vec![0u8; 400], 20);
        let first = walk_patch_stamp(world.get(id).unwrap(), || false).expect("stamped");
        grid.stamp_placeable(id, first, Some(&patch));
        let after_first = grid.clone();
        // The add again: what the grid holds is what the placeable should have.
        let again = walk_patch_stamp(world.get(id).unwrap(), || false);
        assert_eq!(grid.placeable_stamp(id), again);
        assert!(grid.same_bytes(&after_first));
        assert_eq!(grid.stamped_placeables().collect::<Vec<_>>(), [id]);
    }

    /// 0x0074F7A0 ends with `UpdateDoorCollision(0)` (CALL 0x0074F8F0): a door's fade scale is written at its add by its
    /// state, 0.6 (0x00C0CBC8) where it does not block and 1.0 where it does, over what an alpha effect left; in a
    /// conversation or cutscene (the argument 0 leaves the mode's own test, 0x0074E880) it is 1.0.
    #[test]
    fn add_to_scene_0x0074f7a0_ends_with_the_doors_fade_scale_by_its_state() {
        for (blocks, scene_on, scale) in [
            (false, false, OPEN_DOOR_ALPHA),
            (true, false, 1.0),
            (false, true, 1.0),
            (true, true, 1.0),
        ] {
            let (mut world, id) = door_with_effect();
            let mut writes = DoorFadeWrites::default();
            writes.scene(scene_on);
            writes.door(world.get_mut(id).unwrap(), door_open(true, blocks, scene_on));
            assert_eq!(
                world.get(id).unwrap().fade_scale,
                scale,
                "blocks {blocks}, scene {scene_on}"
            );
        }
        assert_eq!(OPEN_DOOR_ALPHA, 0.6);
        // A placeable that is not a door (`UpdateDoorCollision` tests BaseType 1 first, 0x0074E854) is never drawn open.
        for blocks in [true, false] {
            assert!(!door_open(false, blocks, false));
        }
    }

    /// 0x0074F7A0 for a placeable with no model (the holder's slot 0x60 answers null, JZ 0x0074F80E): the mask stays -1
    /// and it is never stamped; with a model the mask taken decides, and a door may always be.
    #[test]
    fn add_to_scene_0x0074f7a0_never_stamps_a_placeable_with_no_model() {
        assert!(!stamps(false, None));
        assert!(stamps(false, Some(0)));
        assert!(stamps(false, Some(0x8100_0004)));
        assert!(!stamps(false, Some(1)));
        assert!(stamps(true, None));
        assert!(stamps(true, Some(1)));
    }

    #[test]
    fn an_open_door_is_translucent_only_outside_a_conversation() {
        assert!(door_open(true, false, false));
        assert!(!door_open(true, true, false));
        assert!(!door_open(true, false, true));
        assert!(!door_open(false, false, false));
        // The door's write replaces what an alpha effect left (one field, 0x00699F60), and its draw is the scene's fade times it.
        /// Fixture: a fade an alpha effect left on the door before its write.
        const ALPHA_EFFECT_LEFT: f32 = 0.25;
        let mut world = crate::world::World::default();
        let id = world.add(ObjectType::Placeable, "d", "d", 0, Vec3::ZERO);
        let o = world.get_mut(id).unwrap();
        o.fade_scale = ALPHA_EFFECT_LEFT;
        set_door_fade_scale(o, true);
        assert_eq!(world.get(id).unwrap().fade_scale, OPEN_DOOR_ALPHA);
        set_door_fade_scale(world.get_mut(id).unwrap(), false);
        assert_eq!(
            crate::world::objects::scene::draw_alpha(&world, id),
            crate::world::objects::scene::scene_alpha(&world, id)
        );
        assert_eq!(world.get(id).unwrap().fade_scale, 1.0);
    }
}
