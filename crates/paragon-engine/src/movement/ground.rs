//! The level's collision (issue #72): its static shapes and its placeables', as a scene a ray is cast through
//! (paragon-assets's `Collision`: DAOLib's decoded assets queried by CPU PhysX), and what the engine asks of it.
//!
//! - **GroundHeight** (0x00685430, lib-agent-2's reading, DAOLib dev/PATHFINDING.md and the listing read for this; its
//!   block in PATHFINDING.md): ray 1 from z + 3.0 m straight down, unbounded; its hit is the ground unless it is
//!   Nonwalkable (0x01000000). Else ray 2 from z + 100 m down, every hit, the one not Nonwalkable whose z is nearest
//!   the input z, which brings a creature put below the ground back onto it; the input z kept where neither meets
//!   anything. The mask: where the area's chunk manager answers 0x0067B4D0 true it is 0x24 (placeables and static
//!   geometry), where it answers false 0x02000000 (Walkable). 0x0067B4D0 tests the level layout's ChunkManager +0x7C,
//!   the `.arl`'s EnvAreaChunkIsChunk (3122), stored by the layout's load 0x005D1290 (lib-agent-2): a chunked (terrain)
//!   area such as the Wilds, whose ground is static geometry not marked Walkable (0x80002020), takes 0x24; an interior,
//!   whose floors are Walkable, 0x02000000.
//! - **A walking creature** (0x006B6880 and 0x006B2220, lib-agent-2's reading; DAOLib dev/PATHFINDING.md, "The
//!   controller's descriptor and its move"; the controller ported from PhysX's, [`paragon_core::ai::movement::controller`]): a PhysX capsule
//!   controller moved by (the step's xy, -9.81) with mask 0x2011134, stepOffset 0.5, skin 0.1, slope limit 0.5000017,
//!   constrained climbing, the other creatures' controllers its obstacles: walls, placeables and creatures stop it or
//!   turn it along them, and its x, y and z are the capsule's, read back each frame; the grid's height is never z.
//!   [`Ground::controller_step`] runs it over the level's shapes and the placeables' that are on.
//!   [`Ground::walk_height`] is the ray a walker outside the script world takes (a level shown alone): from the
//!   creature's z + 0.5 (the step) over the 9.81 m fall, mask 0x2011134, the step cut into pieces of 0.25 m, each ray
//!   starting high enough for the climb a capsule makes over a piece.
//! - **The eye-to-eye ray** (0x0067C530, DAOLib dev/COLLISION.md): mask 0x24, z + 1.8 at both ends.
//! - **A creature's room** (0x00695D70 over ChunkManager slot 2, 0x005D1E00, DAOLib dev/COLLISION.md section 3): a ray
//!   from (x, y, z + h + 2.0) straight down, unbounded, mask 0x20 (static geometry), the first hit whose actor has a
//!   room id; the id is the actor record's EnvRoomID, the same numbering as the layout's room list and each `.rml`'s
//!   EnvRoomVisibilityList; h is the object's `GetHeight(0)` (slot 0x1B0, added at 0x00695DA5:
//!   [`paragon_core::world::objects::get_height`]). [`Ground::room_of`] casts it once for a creature and keeps it while
//!   the creature stands still. `IAreaLayout::RoomAt` (0x005D1E00) takes the hits in the order the scene's
//!   RaycastAllRay (slot 0x20, 0x005D1EB7) lists them, where the shim takes the nearest first (the SDK's report order,
//!   inferred); it passes over a hit whose flags (+0x20) have bit 2, a placeable's shape (0x005D1F16), as the shim's
//!   room hits do. The first room in the area's room list wins. A miss gives the layout chunk outdoors and no room
//!   indoors (the layout's slot 0x14, 0x005D1F7D, and LoadInteriorRooms 0x005C912C).
//! - **The area query's room test** (0x00685B50, lib-agent-2's reading): [`Ground::views`], a newcomer in the
//!   perceiver's room or in one its room sees; a perceiver in no room sees no one.
//! - **A placeable's shapes** from its model's `.phy` placed by its place and facing; a door's stay and take one groups
//!   mask by its state (0x0074D350, [`paragon_core::world::objects::placeables::set_collision_blocking`]: its own while
//!   it blocks, else Items alone), the others keep each shape's own.
//!
//! The level's shapes are its `.opf`'s, or where it has none (the Wilds, ost100d, the add-ins' levels) the `.arl`'s
//! EnvStatPhysData, the same collection in NXU's binary form, which core reads into the same shapes (DAOLib #197,
//! checked equal on the 132 levels with both). Eight levels have neither (brc201d, combat2, den510c, lak519d, orz703d
//! and three test levels). Their scene in the exe holds the placeables' shapes alone (`LoadEnvStatPhys` 0x00822B10
//! returns early at 0x00822B4E and 0x00822B79), and so does the area's one scene here ([`current`]): the rays are cast
//! through it, a placeable alone blocking them, and the walk asks it as every query does: GroundHeight finds nothing
//! there and keeps the height asked at (0x00685430), and a controller that finds no floor keeps its creature's z
//! (`CCCreature::SyncPositionFromController` 0x006B2220's airborne branch).

mod clock;
mod placeables;
mod queries;
mod rooms;
mod scene;
mod walking;

pub use clock::{PhysicsClockPlugin, PhysicsClockSet, PhysicsStep};
pub use placeables::has_collision_event;
#[cfg(test)]
pub(crate) use placeables::{KinematicNode, TestPropShape, TestPropShapeKind, shapes_now};
pub(crate) use placeables::{kinematic_shapes, model_shapes, placeable_blocking, placeable_shapes};
pub(crate) use queries::{CURSOR_HITS, PlaceableContact};
pub use queries::{CURSOR_MASK, SIGHT_MASK};
pub(crate) use rooms::RoomLookup;
pub(crate) use scene::clear_current;
pub use scene::{Ground, GroundScene, attach_to_physics_scene, current};

#[cfg(test)]
mod tests;
