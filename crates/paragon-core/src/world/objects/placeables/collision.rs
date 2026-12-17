use super::super::placeable::state_of;
use crate::math::{Vec2, Vec3};
use crate::world::doors;
use crate::world::game::Data;
use crate::world::interact;

/// `CCPlaceable::Covers` (0x0074DC40) tests the current walk patch's four corner cells grown by half a
/// cell. Rotate from +Y to the full orientation before projecting to XY so a tilt narrows the patch.
/// The host's PWK reader provides no heights, so each corner starts at local z = 0.
pub fn covers(
    data: &dyn Data,
    placeable: Option<&crate::world::objects::placeable::Placeable>,
    place: &crate::world::state::object::place::Place,
    model: &crate::world::state::object::model_state::ModelState,
    point: Vec2,
) -> bool {
    let state = state_of(placeable);
    let Some(patch) = data.walk_patch(model.appearance, state) else {
        return false;
    };
    if patch.rows <= 0 || patch.columns <= 0 {
        return false;
    }
    let (lo, hi) = patch.bounds(patch.cell * 0.5);
    let turn = crate::math::Quat::from_to(Vec3::Y, place.orientation);
    let corners = [lo, Vec2::new(hi.x, lo.y), hi, Vec2::new(lo.x, hi.y)];
    let poly = corners.map(|p| turn.rotate(p.extend(0.0)).xy() + place.position.xy());
    interact::point_in_polygon_2d(point, &poly)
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
    /// `PhysicsObject::GetGroupsMask` 0x00839080) while its state blocks (`DoorBlocks` 0x0074BCC0), else 1, Items. So
    /// an open door's shapes leave the walkers' (0x02011134), sight's (0x24) and the arrows' (0x1024) masks and stay in
    /// the cursor's (the host's `CURSOR_MASK`): its leaf is still clicked.
    Door { blocks: bool },
    /// A dead placeable, no door, of a type removed when dead: `CCPlaceable::SetCurrentHealth` (0x0074E8E0) calls
    /// `SetCollisionBlocking(0)` (at 0x0074E92A) and so writes [`DOOR_OPEN_MASK`] over every shape
    /// ([`set_collision_blocking`] with `blocks` clear): out of the walkers', sight's and the arrows' masks, still
    /// clicked. Nothing writes another mask over such a placeable's shapes after (`UpdateDoorCollision` 0x0074E850, the
    /// only other caller of 0x0074D350, is a door's alone).
    Dead,
}

impl Shapes {
    /// Whether the placeable's shapes are in the scene: all but an inactive placeable's.
    pub fn in_scene(self) -> bool {
        self != Self::Off
    }

    /// The groups mask written over every shape of the placeable, its trigger twins included
    /// ([`crate::physics::physics_actor::shape_groups_mask`]): a door's by [`set_collision_blocking`], `object_mask`
    /// (its physics object's groups mask as made, asked of a blocking door alone) or [`DOOR_OPEN_MASK`]; a dead one's
    /// [`DOOR_OPEN_MASK`]; none where nothing was written and each shape keeps its own.
    pub fn written_mask(self, object_mask: impl FnOnce() -> u32) -> Option<u32> {
        match self {
            Self::Door { blocks } => Some(set_collision_blocking(blocks, if blocks { object_mask() } else { 0 })),
            Self::Dead => Some(set_collision_blocking(false, 0)),
            Self::Off | Self::Own => None,
        }
    }
}

/// The groups mask `CCPlaceable::SetCollisionBlocking` (0x0074D350, `MOV ECX, 0x1` at 0x0074D39A) writes over a door's
/// shapes while its state does not block: Items alone.
pub const DOOR_OPEN_MASK: u32 = 0x1;

/// `CCPlaceable::SetCollisionBlocking` (0x0074D350): the groups mask written over every shape of a door's physics
/// object (slot 0x58 -> `PhysicsActor::SetGroupsMask` 0x0081E5F0): `own_mask`, the object's groups mask as made
/// (+0x6D8, `PhysicsObject::GetGroupsMask` 0x00839080), while `blocks`, else [`DOOR_OPEN_MASK`]. A placeable with no
/// physics object has nothing written (0x0074D379); the host's is a prop with no shapes.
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
/// `CCPlaceable::SetCurrentHealth` (0x0074E8E0): at health below 1 a type removed when dead (`IsRemovedWhenDead`
/// 0x0074D1B0, `removed_when_dead`) has `SetCollisionBlocking(0)` (0x0074E92A), so its shapes take Items alone
/// ([`Shapes::Dead`]). As the walk patch's ([`crate::world::doors::patch_lost_dead`]), the state's health stands for
/// the call. An inactive placeable's shapes are out of the scene all the same.
///
/// The call makes no base-type test: a door's mask is opened too, and stays open
/// ([`Placeable::collision_opened_by_death`](crate::world::objects::placeable::Placeable)) until `UpdateDoorCollision`
/// (0x0074E850: `SetCollisionBlocking(DoorBlocks())`) writes it again, at its next state change
/// (`ForScript_SetPlaceableState` 0x0074F9D0), at `AddToScene` (0x0074F7A0) or at `ShowRoofsForScene` (0x006403F0).
pub fn placeable_shapes(
    placeable: Option<&crate::world::objects::placeable::Placeable>,
    activity: &crate::world::state::activity::Activity,
    door: bool,
    door_blocks: bool,
    removed_when_dead: impl FnOnce() -> bool,
) -> Shapes {
    let opened = placeable.is_some_and(|p| p.collision_opened_by_death);
    match shapes_of(activity.active, door, door_blocks && !opened) {
        Shapes::Own if doors::patch_lost_dead(placeable, removed_when_dead) => Shapes::Dead,
        shapes => shapes,
    }
}

/// Determine the collision mask and the owner's sight response from the same loaded BaseType.
/// A door always blocks a hit, but its open mask excludes it from the sight ray.
pub fn collision_for(
    activity: &crate::world::state::activity::Activity,
    placeable: Option<&super::super::placeable::Placeable>,
    model: &crate::world::state::object::model_state::ModelState,
    data: &dyn Data,
) -> (Shapes, bool) {
    use super::super::{door, placeable};
    let base = placeable::base_type_of(placeable, data, || model.appearance);
    let door = activity.active && base == Some(door::DOOR_BASE_TYPE);
    let blocks = door && door::door_blocks_sight(placeable, Some(activity), Some(model), data);
    let shapes = placeable_shapes(placeable, activity, door, blocks, || {
        placeable::removed_when_dead(data, model.appearance)
    });
    (
        shapes,
        crate::game::combat::attack::line_of_sight::placeable_blocks_sight(base),
    )
}
