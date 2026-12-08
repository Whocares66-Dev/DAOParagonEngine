use super::super::placeable::state_of;
use crate::math::{Vec2, Vec3};
use crate::world::doors;
use crate::world::game::Data;
use crate::world::interact;

/// `CCPlaceable::Covers` (0x0074DC40): whether a point is over a placeable's walk patch for its current state. The
/// patch's rectangle is its four corner cells (`corners`, each as `Pathfinding::Grid::CellPosition` 0x00A49B70 gives it
/// in the patch's own frame: the grid's origin (+0, +4) plus the index times the cell size (+0x30) plus the offset
/// +0x38; the calls' (row, column) are (0, 0), (0, columns - 1), (rows - 1, columns - 1) and (rows - 1, 0), columns
/// +0x20 and rows +0x24, so in x and y the corners run (0, 0), (max, 0), (max, max), (0, max)) grown by half a cell
/// (+0x30 * 0.5) outward, turned by `Quaternion::FromTo` (0x004EDF80, at 0x0074DE48) of +y onto the placeable's
/// orientation vector (+0x130) as it is, in 3-D (`Quaternion::RotateVector` 0x004CB6D0), and moved to the placeable's
/// place, then tested as a polygon in x and y (`Geometry::PointInPolygon2D`). So a placeable faced along a never-set
/// (0, 0, 0) vector is turned as one faced along +x (FromTo's [`Vec3::normalized_or_x_axis`]), and a tilted one's patch
/// is narrowed by the tilt.
///
/// Left: the corners' height. `CellPosition` gives each corner its cell's height (`Grid::CellHeight` 0x00A492D0 at
/// 0x00A49BC9), 0 for a grid with no heights (0x00A492DD); the exe reads a patch with the area grid's own loader
/// (`CCPlaceable::LoadWalkPatches` 0x007500E0 -> `AreaGridEntry::AreaGridEntry` 0x00A48D90), so a `.pwk` that held
/// heights would give them. The corners are taken at 0 here: the host's reader hands over no heights
/// ([`crate::ai::pathfinding::placeable_patch::WalkPatch`] holds none), and a height reaches x and y only through a
/// tilted orientation, a turn about z leaving them as they are.
pub fn patch_covers(corners: &[Vec2; 4], cell: f32, orientation: Vec3, at: Vec2, point: Vec2) -> bool {
    let h = cell * 0.5;
    let grow = [[-h, -h], [h, -h], [h, h], [-h, h]];
    let turn = crate::math::Quat::from_to(Vec3::Y, orientation); // CALL 0x004EDF80 at 0x0074DE48
    let poly: [Vec2; 4] = std::array::from_fn(|i| {
        let corner = Vec3::new(corners[i].x + grow[i][0], corners[i].y + grow[i][1], 0.0);
        turn.rotate(corner).xy() + at // CALL 0x004CB6D0, then ADDPS of +0x120
    });
    // 0x0074DF66: `Geometry::PointInPolygon2D` (0x004EB100).
    interact::point_in_polygon_2d(point, &poly)
}

/// `CCPlaceable::Covers` (0x0074DC40): whether a point is over a placeable's walk patch for its current state
/// ([`patch_covers`]), the patch the host's for the placeable's appearance and state
/// ([`crate::world::game::Data::walk_patch`]). Nothing is covered where there is no patch for the state (0x0074DC84,
/// 0x0074DC97, 0x0074DCA1) or it has no rows or no columns (0x0074DCAB, 0x0074DCB5). The corners are the patch's cells
/// (0, 0), (0, columns - 1), (rows - 1, columns - 1) and (rows - 1, 0) by `Pathfinding::Grid::CellPosition`
/// (0x00A49B70: the index times the cell plus the padding plus the base, on the x87 stack, rounded once to a float);
/// the place (+0x120) and facing (+0x130) are the placeable's own.
pub fn covers(
    data: Option<&dyn Data>,
    placeable: Option<&crate::world::objects::placeable::Placeable>,
    place: &crate::world::state::object::place::Place,
    model: &crate::world::state::object::model_state::ModelState,
    point: Vec2,
) -> bool {
    let state = state_of(placeable);
    let Some(patch) = data.and_then(|d| d.walk_patch(model.appearance, state)) else {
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
    patch_covers(&corners, patch.cell, place.orientation, place.position.xy(), point)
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
/// Left: a door (BaseType 1) keeps its state's shapes. The call makes no base-type test, but a door's mask is written
/// again by `UpdateDoorCollision` (0x0074E850: `SetCollisionBlocking(DoorBlocks())`) at its next state change
/// (`ForScript_SetPlaceableState` 0x0074F9D0), at `AddToScene` (0x0074F7A0) and at `ShowRoofsForScene` (0x006403F0), so
/// which mask a dead door has is the order of those calls, which the health alone does not give; and no door type is
/// removed when dead (DAOLib dev/PLACEABLES.md: every `StateCnt_Door` type has `RemoveWhenDead` 0).
pub fn placeable_shapes(
    placeable: Option<&crate::world::objects::placeable::Placeable>,
    activity: &crate::world::state::activity::Activity,
    door: bool,
    door_blocks: bool,
    removed_when_dead: impl FnOnce() -> bool,
) -> Shapes {
    match shapes_of(activity.active, door, door_blocks) {
        Shapes::Own if doors::patch_lost_dead(placeable, removed_when_dead) => Shapes::Dead,
        shapes => shapes,
    }
}
