//! The level's collision (issue #72): its static shapes and its placeables', as a scene a ray is cast through
//! (daolib-sys's `Collision`: DAOLib's decoded assets queried by CPU PhysX), and what the engine asks of it.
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
//!   controller's descriptor and its move"; the controller ported from PhysX's, [`controller`]): a PhysX capsule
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
//!   room hits do; the first the area's room list holds is the room, and with none it answers the layout chunk (the
//!   layout's slot 0x14, 0x005D1F7D; core's `room_from_hits`).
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
//! through it, a placeable alone blocking them, and the walk keeps the walk grid's heights there ([`Ground::walk`]).

use crate::scripting::install_data::InstallData;
use crate::vector::ToCore;
use bevy::math::Affine3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Collision, Geometry, Hit, Index, TreeActor};
use paragon_core::ai::movement::controller;
use paragon_core::ai::pathfinding::placement::walk_segment;
use paragon_core::input::pick::{NONWALKABLE, SELECTION};
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::physics::physics_scene::raycast_all_segment_casts;
use paragon_core::world::objects::placeables::Shapes;
use paragon_core::world::rooms::RoomMasks;
use paragon_data::tables::Tables;
use std::collections::HashSet;
use std::sync::{Arc, Mutex, RwLock};

/// The mask of the eye-to-eye ray: placeables and static geometry.
pub const SIGHT_MASK: u32 = 0x24;
/// The cursor's ray (`GameModeExplore::CastCursorRay` 0x0070B590): `World::Raycast` (0x006497A0) with mask 0x2607 and
/// its selection-volume flag, which ORs in 0x20000 (0x00649841) before the scene's `RaycastAllRay` (0x0082E830, the
/// AND filter of DAOLib dev/COLLISION.md section 1: a shape is met when its bits0 shares a bit with the mask).
pub const CURSOR_MASK: u32 = 0x2607 | SELECTION;
/// The most shapes `RaycastObjectIds`' ray keeps (the engine's vector is unbounded; a bolt's step through a level meets
/// few).
const OBJECT_IDS_HITS: usize = SOUND_RAY_HITS;
/// The most hits the cursor's ray keeps (CastCursorRay's 0x20).
pub(crate) const CURSOR_HITS: usize = 32;
/// The most shapes a sound's ray keeps (the engine's vector is unbounded; a ray through a level meets few).
const SOUND_RAY_HITS: usize = 64;
/// The mask 0x0067CFA0 casts under for any flag but 0 (0x0067CFF0..0x0067D03A, DAOLib dev/PATHFINDING.md :636;
/// 0x0067D038 leaves ECX at it for a nonzero flag: 0x2011134 less the creature controllers' 0x10).
const SAFE_FLAG_MASK: u32 = 0x0201_1124;
const WALKABLE: u32 = 0x0200_0000;
/// GroundHeight's first ray starts this far above the input z, its second this far; both go down
/// without end (FLT_MAX in the engine; far below any level here).
const LIFT: f32 = 3.0;
const RAY2_LIFT: f32 = 100.0;
/// The most hits ray 2 of GroundHeight keeps (the engine's vector is unbounded; a ray down through a level meets few).
const RAY2_HITS: usize = SOUND_RAY_HITS;
const REACH: f32 = 100_000.0;
/// The mask of the creature's capsule controller's moves.
const WALK_MASK: u32 = controller::MOVE_MASK;

/// What a physics particle lands on: the mask a splat's own probes take (0x20: SpawnSplat 0x005405E0, both queries,
/// `push 0x20` at 0x00540ada). For the particle's actor: its shape has +0xD0 = 0x40 and +0xD4 = 6 or 1 (both inferred,
/// render-42's reading of 0x00551908), as `PhysicsSpriteParticle::CreatePhysicsActor` (0x00554080) makes it: +0xD0 =
/// 0x40 at 0x00554121, +0xD4 = 6 when the emitter's +0x20C is 1, else 1 (0x00554131..0x00554153), and what group 0x40
/// means, whether drops hit creatures, is still to be read in the exe.
const PARTICLE_MASK: u32 = 0x20;

/// How far a splat's ray goes down: unbounded as read; this is the level's depth at most.
const SPLAT_RAY: f32 = 1000.0;
const STEP_OFFSET: f32 = 0.5;
const FALL: f32 = 9.81;
/// The controller's slope limit, 60 degrees (0x008E6020, read as a cosine; lib-agent-2): a capsule
/// moved a horizontal distance d climbs a slope it may stand on by up to d * tan 60.
const SLOPE_TAN: f32 = 1.732_050_8;
/// The longest horizontal piece a step is cut into, so the climb a piece allows stays near the
/// capsule's own (a long step, at a slow frame or a fast run, would otherwise reach a floor
/// overhead, or lose the one it climbs).
const SUBSTEP: f32 = 0.25;

pub struct GroundScene {
    collision: RwLock<Collision>,
    /// Whether the level's static physics was put in (`PhysicsScene::IsStaticPhysicsLoaded` 0x0082D7E0, the scene's
    /// +0x18B, which `PhysicsScene::LoadStaticPhysics` 0x0082B990 sets at 0x0082BB6D once the collection is
    /// instantiated and nothing clears): so for the level's scene, not for the scene of the placeables alone.
    static_physics: bool,
    /// A chunked (terrain) area: GroundHeight's ray is mask 0x24, else 0x02000000 (above).
    chunked: bool,
    /// Each room's number and the numbers of the rooms it sees (its `.rml`'s EnvRoomVisibilityList), for the rooms
    /// whose `.rml` was read.
    sees: HashMap<i32, Vec<i32>>,
    /// The rooms (or a chunked area's chunks) the area's load made from the layout's room list, each with its masks as
    /// built once they are all made ([`paragon_core::world::rooms::build_room_masks`]): the list `RoomAt` finds a room
    /// in (`GetRoomById` 0x005CFAF0). `IAreaLayout::Load` (0x005D1290) maps each element's place in the `.arl`'s list
    /// (field 0xBC8) to its room number (0xBD7) in the map at +0x448 (0x005D1899), and the load makes room `key` with
    /// the number that map holds for `key` (`GetRoomIdOfCell` 0x005D0E20, then `NewRoom` 0x005C8D10).
    room_masks: std::collections::HashMap<i32, RoomMasks>,
    /// Each room's EnvRoomConnectivityList, for the rooms that have one (rooms.rs).
    connects: HashMap<i32, Vec<i32>>,
    /// A creature's room as last cast, with the position it was cast at.
    rooms: Mutex<HashMap<u32, (CoreVec3, i32)>>,
    /// The install, for the tables an object's `GetHeight` reads (its room's ray, [`Ground::room_of`]); none in a test.
    install: Option<Arc<Index>>,
    /// Each placeable in the scene by its prop: its owner, and what its actors hold for the trigger report ([`Prop`]).
    props: Mutex<HashMap<u32, Prop>>,
}

/// A placeable in the scene: the script object it belongs to, whether it blocks sight (`CCPlaceable::BlocksSight`:
/// placeable base type 1 or 8), and what its physics object holds that the trigger report asks
/// ([`Ground::box_overlaps`]): its boxes, the groups mask last written over its shapes and whether its shapes are in
/// the scene. The scene's own queries hold the same state in the collision scene, written together
/// ([`Ground::apply_shapes`]).
struct Prop {
    owner: u32,
    blocks_sight: bool,
    /// Where it is placed: its place, turned by its facing.
    placed: Affine3A,
    /// Its `.phy`'s boxes, each with the trigger twin `CreateTriggerShapes` (0x00820120) would make of it.
    boxes: Vec<PropBox>,
    /// The mask `SetGroupsMask` (0x0081E5F0) last wrote over every shape, twins included; none while each keeps its own
    /// ([`paragon_core::world::objects::placeables::Shapes::written_mask`]).
    written: Option<u32>,
    /// Whether its shapes are in the scene ([`paragon_core::world::objects::placeables::Shapes::in_scene`]).
    on: bool,
    /// Its kinematic actors' nodes ([`KinematicNode`]), which [`kinematic_shapes`] binds the drawn model's nodes to.
    kinematic: Vec<KinematicNode>,
}

/// A node a placeable's kinematic shapes hang under: its name as the `.phy` gives it, the actor's name
/// `PhysicsObject::FindActorByLooseName` (0x008398F0) compares a model node's with, and the collision scene's key for
/// it, lower case (`Collision::prop_nodes`, [`Ground::set_node_pose`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct KinematicNode {
    pub(crate) actor: String,
    pub(crate) key: String,
}

/// The kinematic nodes of a placeable's `.phy` for the collision scene's keys `keys` (lower case): each key with the
/// node name the file gives the shapes under it, the first of the file's order; a key no shape's node gives is its own
/// name.
fn kinematic_nodes_of(phy: &[u8], keys: &[String]) -> Vec<KinematicNode> {
    let shapes = daolib_sys::physics_shapes(phy);
    keys.iter()
        .map(|key| KinematicNode {
            actor: shapes
                .iter()
                .find(|s| s.node.to_ascii_lowercase() == *key)
                .map_or_else(|| key.clone(), |s| s.node.clone()),
            key: key.clone(),
        })
        .collect()
}

/// A box of a placeable's `.phy` as its actor holds it.
struct PropBox {
    /// The model node it hangs under, lower case, where that node's actor is kinematic (a door's leaf) and follows it
    /// ([`Ground::set_node_pose`]).
    follows: Option<String>,
    /// Its node's pose in the model: the `.mmh`'s rest pose ([`node_frame`]), or where a kinematic node now is.
    node: Affine3A,
    /// Its own pose under its node, the `.phy`'s.
    local: Affine3A,
    half_extents: Vec3,
    /// Its own groups mask, the `.phy`'s bits0.
    own: u32,
}

/// The level's collision scene.
#[derive(Resource, Clone)]
pub struct Ground(pub Arc<GroundScene>);

/// The physics scene's clock this frame (core's [`paragon_core::physics::physics_scene::SceneClock`]): the substeps of
/// [`paragon_core::physics::physics_scene::MAX_TIMESTEP`] the scene takes, which its cloth, its physics particles and
/// its trigger reports advance by.
#[derive(Resource, Default)]
pub struct PhysicsStep {
    clock: paragon_core::physics::physics_scene::SceneClock,
    /// The substeps taken this frame.
    pub substeps: u32,
}

impl PhysicsStep {
    /// The time the scene stepped by this frame.
    pub fn seconds(&self) -> f32 {
        self.substeps as f32 * paragon_core::physics::physics_scene::MAX_TIMESTEP
    }
}

/// Puts the physics scene's clock in the frame ([`simulate_physics`]), once whichever plugin asks first.
pub struct PhysicsClockPlugin;

impl Plugin for PhysicsClockPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PhysicsStep>()
            .add_systems(PreUpdate, simulate_physics);
    }
}

/// `PhysicsScene::Simulate` (0x0082CCC0) once a frame, before what it steps: the frame's time handed to the scene's
/// clock, none while the world's clocks stand (`SetWorldClocksStopped` 0x005D5540 pauses the scene, 0x00821030). The
/// time is the frame's (`Time`), where the exe's physics timer (`PhysicsManager::GetTimer`, updated by
/// `PhysicsWorld::BeginUpdate` 0x008370C0) reads real time: the two part only where the frame's is capped (at 0.1 s
/// here, 1 s in `Simulate`), which changes the fraction carried and not the one substep taken. Exclusive: the clocks'
/// state is the rules' world's.
fn simulate_physics(world: &mut World) {
    let elapsed = world.get_resource::<Time>().map_or(0.0, |t| t.delta_secs());
    let stopped =
        crate::scripting::rules::has_rules(world) && crate::scripting::rules::rules(world).world_clocks_stopped();
    let mut step = world.resource_mut::<PhysicsStep>();
    step.substeps = step.clock.simulate(elapsed, stopped);
}

/// The scene of the area shown, for the script host (a `Data` is made in many places).
static CURRENT: RwLock<Option<Ground>> = RwLock::new(None);

/// The scene of the area shown: every area has one (`CCArea::CCArea` 0x00688CB0 calls `EclipseGame::CreateScene`
/// 0x0040AE60 at 0x006892AE), holding its level's static physics where it has some and its placeables' shapes. The
/// rays that meet what is there are cast through it whatever it holds: the eye-to-eye ray and the line of sight
/// (`CCArea::IsSegmentClear` 0x0067C530, `CCArea::LineOfSight` 0x0067C3F0, mask 0x24), the camera's pull-in
/// (`CameraRig` 0x006C3710), the cursor's pick (`CastCursorRay` 0x0070B590) and a sound's occlusion
/// (`SoundOcclusionCache::Query` 0x00A2C700); a placeable alone blocks them on a level with no static physics.
pub fn current() -> Option<Ground> {
    CURRENT.read().ok().and_then(|g| g.clone())
}

/// [`current`] where the level's static physics is in it ([`Ground::walk`]).
pub fn walk_scene() -> Option<Ground> {
    current().filter(Ground::is_static_physics_loaded)
}

/// `GraphicsStructures::SpeedTreeInstance::AttachToPhysicsScene` (0x00531E90), for the level's placed trees at once
/// (the exe is called per tree as it is placed, 0x005CC005, every tree of an area with the one scene): whether the
/// trees' actors were made in `scene`. Nothing is made and false is answered with no scene (0x00531E96) and where the
/// scene's static physics is loaded (0x00531EAD, the scene's slot 0x94, `PhysicsScene::IsStaticPhysicsLoaded`
/// 0x0082D7E0): the area's load puts the static physics in (`CCArea::LoadLayout` 0x0067F290 ->
/// `CCArea::LoadLevelPhysics` 0x0067D850, the `.arl`'s or else the `.opf`'s) before its trees are placed
/// (`CCArea::LoadStaticPhysicsFile` 0x0067B210 -> `EC::ChunkManager::LoadStatic` 0x005CA590 -> `BuildTreeForests`
/// 0x005CBDE0), so a level with static physics gets no actor of a tree (what its trees stop is what that collection
/// holds), and only a level with none does. Otherwise each tree's actor is made (0x00531F03, `CreatePhysicsActor`
/// 0x005313E0, [`Ground::add_trees`]) and true is answered.
///
/// Not ported: the exe's handle on the scene (the scene's slot 4, `CreatePhysicsObject` 0x0082C400, at 0x00531EBF, kept
/// at the instance's +0xE0) and the release of the one it held before with its actor (0x00531EC1 to 0x00531EFB), which
/// are how the exe owns the actor; here the scene owns the shapes, and each read of a level makes a new scene
/// ([`Ground::read`]), so no tree comes with an actor of an earlier attach.
pub fn attach_to_physics_scene(scene: Option<&Ground>, trees: &[TreeActor]) -> bool {
    let Some(scene) = scene else {
        return false;
    };
    if scene.is_static_physics_loaded() {
        return false;
    }
    scene.add_trees(trees);
    true
}

/// A controller's posed capsule for stateless PhysX queries (0x006B1600, DAOLib dev/COLLISION.md section 5).
pub fn controller_geometry(placed: paragon_core::world::placement::Placed) -> Geometry {
    let c = placed.controller;
    let CoreVec3 { x, y, z } = placed.feet;
    let mid = z + c.above;
    Geometry::Capsule {
        a: [x, y, mid - c.height * 0.5],
        b: [x, y, mid + c.height * 0.5],
        radius: c.radius,
    }
}

impl Ground {
    /// The scene of a level: its static physics (its `.opf`, or its `.arl`'s) where it has readable shapes, else none
    /// (`LoadEnvStatPhys` 0x00822B10 returns early at 0x00822B4E and 0x00822B79), the placeables' shapes put in after
    /// ([`placeable_shapes`]). Replaces [`current`].
    pub fn read(install: &Arc<Index>, level: &str) -> Self {
        let ground = Self::scene(install, level);
        if let Ok(mut current) = CURRENT.write() {
            *current = Some(ground.clone());
        }
        ground
    }

    /// Whether this is another scene than the one `seen` held (none at first), `seen` holding this one after: a
    /// system that keeps what it put in a scene (its placeables' props, the poses it sent) starts over in a new scene,
    /// a level's read again ([`Ground::read`]), and not in the same one marked changed, whose props stay in it (#580: a
    /// scope over the resource re-inserted it, every placeable was put in again as a prop of its own, and a door opened
    /// after kept its shut copy across the doorway).
    pub(crate) fn replaces(&self, seen: &mut std::sync::Weak<GroundScene>) -> bool {
        let new = seen.upgrade().is_none_or(|was| !Arc::ptr_eq(&was, &self.0));
        if new {
            *seen = Arc::downgrade(&self.0);
        }
        new
    }

    /// The scene itself where the level's static physics is in it, none otherwise
    /// (`PhysicsScene::IsStaticPhysicsLoaded` 0x0082D7E0): the walk, the ground's height, the creatures' controllers
    /// and their snap ask it there alone, and keep the walk grid's heights on a level with none (Paragon's: the exe's
    /// would meet the placeables' shapes alone there, and nothing under them).
    pub fn walk(&self) -> Option<&Self> {
        self.is_static_physics_loaded().then_some(self)
    }

    /// The area's scene in the world where its static physics is in it ([`Ground::walk`]).
    pub fn walk_of(world: &World) -> Option<&Self> {
        world.get_resource::<Self>().and_then(Self::walk)
    }

    fn scene(install: &Arc<Index>, level: &str) -> Self {
        let _phase = daolib_sys::profile::phase("Ground::read");
        // PARAGON_NO_GROUND: no collision, the walk grid's heights as before (for comparing pictures).
        let disabled = std::env::var_os("PARAGON_NO_GROUND").is_some();
        // The .opf's XML where there is one, else the .arl's EnvStatPhysData, the same collection in
        // NXU's binary form (core reads both into the same shapes, DAOLib #197).
        let physics = install
            .read(&format!("{level}.opf"))
            .map_err(|e| e.to_string())
            .or_else(|_| {
                install
                    .read(&format!("{level}.arl"))
                    .map_err(|e| e.to_string())
                    .and_then(|arl| daolib_sys::Grid::parse(&arl).map_err(|e| e.to_string()))
                    .map(|grid| grid.collision)
                    .and_then(|c| {
                        if c.is_empty() {
                            Err("no static physics in its .opf or .arl".to_string())
                        } else {
                            Ok(c)
                        }
                    })
            });
        let ground = physics.and_then(|bytes| {
            if disabled {
                return Err("PARAGON_NO_GROUND".to_string());
            }
            let mut collision = Collision::new();
            let shapes = collision.add_level(&bytes).map_err(|e| e.to_string())?;
            info!(
                "{level}: collision of {shapes} shapes, {} triangles",
                collision.triangle_count()
            );
            Ok(collision)
        });
        let layout = install
            .read(&format!("{level}.arl"))
            .and_then(|bytes| daolib_sys::LevelLayout::parse(&bytes))
            .ok();
        let (sees, connects) = layout.as_ref().map(|l| room_visibility(install, l)).unwrap_or_default();
        let list: Vec<i32> = layout.iter().flat_map(|l| l.rooms.iter()).map(|(id, _)| *id).collect();
        let chunked = layout.as_ref().is_some_and(|l| l.chunked);
        let (collision, static_physics) = match ground {
            Ok(collision) => (collision, true),
            Err(e) => {
                warn!("{level}: no static physics: {e}");
                (Collision::new(), false)
            }
        };
        Self::of(
            collision,
            static_physics,
            chunked,
            &list,
            (sees, connects),
            Some(install.clone()),
        )
    }

    /// A scene of `collision` and the layout's rooms: `list` the room list's numbers in order, with each read room's
    /// visibility and connectivity lists; the rooms' masks built once here, as the area's load builds them.
    fn of(
        collision: Collision,
        static_physics: bool,
        chunked: bool,
        list: &[i32],
        (sees, connects): RoomLists,
        install: Option<Arc<Index>>,
    ) -> Self {
        let room_masks =
            paragon_core::world::rooms::build_room_masks(list, |room| sees.get(&room).map(Vec::as_slice), chunked);
        Ground(Arc::new(GroundScene {
            collision: RwLock::new(collision),
            static_physics,
            chunked,
            sees,
            room_masks,
            connects,
            rooms: Mutex::default(),
            install,
            props: Mutex::default(),
        }))
    }

    /// An empty scene for a test to put its own shapes in: no level, no rooms, no install.
    #[cfg(test)]
    pub(crate) fn empty() -> Self {
        Self::of(Collision::new(), false, false, &[], RoomLists::default(), None)
    }

    /// The ground under a point: GroundHeight, the input z where nothing is met.
    pub fn height(&self, at: [f32; 3]) -> f32 {
        self.ground_height(at).map_or(at[2], |h| h.point[2])
    }

    /// `Actor::TraceGroundHeight` (0x007D8EB0), a cutscene actor's ray: from `range` above the point straight down to
    /// -[`REACH`] (the constant 0xC7C35000, -100000.0, 0x007D8EB0), every hit under mask 0x24 (the scene's slot 0x20
    /// call at 0x007D8F3A, PUSH 0x24), and the highest hit without the ignore flag (bit 24, [`NONWALKABLE`]; core's
    /// `trace_ground_height`), none where nothing qualifies.
    pub fn trace_ground_height(&self, at: [f32; 3], range: f32) -> Option<f32> {
        let c = self.0.collision.read().ok()?;
        let [x, y, z] = at;
        let hits: Vec<(f32, bool)> = c
            .cast_all([x, y, z + range], [x, y, -REACH], SIGHT_MASK, RAY2_HITS)
            .into_iter()
            .map(|h| (h.point.into_iter().last().unwrap_or(z), h.bits0 & NONWALKABLE != 0))
            .collect();
        paragon_core::conversation::cutscene::actor::trace_ground_height(&hits)
    }

    /// GroundHeight's hit (its height and normal), none where nothing is met (the engine's hit flag clear).
    /// DAOLib dev/PATHFINDING.md's GroundHeight block, 0x00685430: ray 1 from z + 3 m straight down,
    /// unbounded, mask 0x24 in a chunked area (its hit not Nonwalkable) or 0x02000000; on a miss, ray 2
    /// from z + 100 m down, every hit, the one nearest the input z that is not Nonwalkable. Ray 2 is what
    /// brings a creature put below the ground back onto it (lib-agent-2, #72).
    pub fn ground_height(&self, at: [f32; 3]) -> Option<Hit> {
        let c = self.0.collision.read().ok()?;
        let down = |top: f32| ([at[0], at[1], top], [at[0], at[1], top - REACH]);
        let (from, to) = down(at[2] + LIFT);
        // Ray 1: mask 0x24 and a hit that is not Nonwalkable in a chunked area (0x00685561, 0x0068558B); mask
        // 0x02000000 and any hit, Nonwalkable bit or not, in the others (0x006855AF).
        let ray1 = if self.0.chunked {
            c.cast(from, to, SIGHT_MASK).filter(|h| h.bits0 & NONWALKABLE == 0)
        } else {
            c.cast(from, to, WALKABLE)
        };
        if ray1.is_some() {
            return ray1;
        }
        // Ray 2 casts under 0x24 in every area (0x006855D9: PUSH 0x24), where the others' walkable shapes may be
        // absent.
        let (from, to) = down(at[2] + RAY2_LIFT);
        // One hit a shape, where the ray enters it, as the SDK's all-shapes ray reports: a solid's far face, which the
        // shim's stepping ray also meets, is no hit of the game's (a box above the point answered its underside).
        c.cast_all_front(from, to, SIGHT_MASK, RAY2_HITS)
            .into_iter()
            .filter(|h| h.bits0 & NONWALKABLE == 0)
            .min_by(|a, b| (a.point[2] - at[2]).abs().total_cmp(&(b.point[2] - at[2]).abs()))
    }

    /// The floor under a walker outside the script world at `from` (see the module): the first hit of a ray from 0.5 m
    /// above its z down 9.81 m + 0.5 m, mask 0x2011134; the z kept on a miss. The step from `from` (x, y, z) to `to`
    /// (x, y) is taken in pieces of at most [`SUBSTEP`], each ray starting the step offset plus the piece's length
    /// times tan 60 above the z so far: what a capsule sliding up a slope it may stand on, or stepping up 0.5 m, rises
    /// by. A ray from 0.5 m alone lost a floor that rose faster than that within one step, and the creature walked on
    /// under the ground for good (#72, Ostagar's tower ramp). A scripted creature walks by its controller instead
    /// ([`Ground::controller_step`]).
    pub fn walk_height(&self, from: [f32; 3], to: [f32; 2]) -> f32 {
        let Ok(c) = self.0.collision.read() else { return from[2] };
        let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
        let length = dx.hypot(dy);
        let pieces = (length / SUBSTEP).ceil().max(1.0);
        let piece = length / pieces;
        let mut z = from[2];
        for i in 1..=pieces as u32 {
            let t = i as f32 / pieces;
            let (x, y) = (from[0] + dx * t, from[1] + dy * t);
            let top = z + STEP_OFFSET + piece * SLOPE_TAN;
            if let Some(hit) = c.cast([x, y, top], [x, y, z - FALL], WALK_MASK) {
                z = hit.point[2];
            }
        }
        z
    }

    /// One frame of a walking creature's controller (0x006B6880 then 0x006B2220): its capsule (0x006B1ED0's, `capsule`)
    /// from the feet at `feet` toward `to`, by [`controller::displacement`] and PhysX 5's `PxController::move` (the
    /// exe's PhysX 2.8 controller's counterpart, native/physx_queries.cpp), through the level's shapes and the
    /// placeables' that are on under the move's groups 0x2011134, the other creatures' controllers (`others`: each
    /// one's feet and capsule) its obstacles (PhysX's `Controller::move` takes every other controller its filter keeps
    /// as a capsule of its own radius and height; the game's filter is the interaction flag, DAOLib
    /// dev/PATHFINDING.md). The ground's normal under the creature, which the slide reads, is GroundHeight's there (the
    /// cached ground 0x006954C0); level where nothing is met (RefreshGroundCache sets the cache's normal to (0, 0, 1)
    /// at 0x006954D6..0x006954F1 before the call, and GroundHeight copies the normal out only after a hit, 0x00685480
    /// and 0x00685493 leaving without it).
    pub fn controller_step(
        &self,
        feet: [f32; 3],
        to: [f32; 2],
        capsule: paragon_core::world::placement::Controller,
        others: &[(CoreVec3, paragon_core::world::placement::Controller)],
        slide: &mut controller::Slide,
        dt: f32,
    ) -> controller::Stepped {
        let normal = self.ground_height(feet).map_or([0.0, 0.0, 1.0], |h| h.normal);
        let others: Vec<[f32; 5]> = others
            .iter()
            .map(|(f, k)| [f.x, f.y, f.z + k.above - k.height * 0.5, k.height, k.radius])
            .collect();
        let way = controller::displacement(
            CoreVec3::from_array(feet),
            paragon_core::math::Vec2::from_array(to),
            CoreVec3::from_array(normal),
            slide,
            dt,
        );
        let mut movement = daolib_sys::ControllerMove {
            centre: [feet[0], feet[1], feet[2] + capsule.above],
            radius: capsule.radius,
            height: capsule.height,
            motion: way.to_array(),
            step_offset: controller::STEP_OFFSET,
            contact_offset: controller::SKIN,
            slope_limit: controller::SLOPE_LIMIT,
            min_distance: controller::MIN_DIST,
            elapsed: dt,
            mask: WALK_MASK,
        };
        let moved = self.0.collision.write().ok().and_then(|mut c| {
            let result = c.move_controller(movement, &others).and_then(|first| {
                // The game's outer wrapper retries from the start without stepping after an overhead hit
                // (0x006B6A98..0x006B6B05). The SDK handles all collide/slide/step passes inside each move.
                match controller::retry_step_offset(controller::Flags::from_bits(first.flags)) {
                    Some(step_offset) => {
                        movement.step_offset = step_offset;
                        c.move_controller(movement, &others)
                    }
                    None => Ok(first),
                }
            });
            result.inspect_err(|e| error!("PhysX controller move: {e}")).ok()
        });
        moved.map_or(
            controller::Stepped {
                feet: CoreVec3::from_array(feet),
                grounded: true,
                flags: controller::Flags::default(),
            },
            |m| {
                let flags = controller::Flags::from_bits(m.flags);
                controller::Stepped {
                    feet: Vec3::new(m.centre[0], m.centre[1], m.centre[2] - capsule.above).core(),
                    grounded: flags.down,
                    flags,
                }
            },
        )
    }

    /// The overlap query of SetPosition's snap (0x006B1600, `OverlapCapsule` 0x0082EC20, mask 0x02011134, DAOLib #233):
    /// a creature's vertical capsule against the level's shapes and the placeables' that are on. Boxes, spheres and
    /// capsules are solid in core's test, so a creature wholly inside a crate overlaps it. The creatures' controllers
    /// (the mask's 0x10) are not in the scene: paragon-core's `placement.rs` tests those.
    pub fn overlaps_capsule(&self, feet: [f32; 3], radius: f32, height: f32, above: f32) -> bool {
        self.0
            .collision
            .read()
            .is_ok_and(|c| c.overlaps_capsule(feet, radius, height, above, WALK_MASK))
    }

    /// The overlap query of the controller's growth (`CCCreature::UpdateControllerExtents` 0x006B11D0, `OverlapCapsule`
    /// 0x0082EC20 under paragon-core's `EXTENTS_MASK`, 0x11024): the capsule against the level's shapes and the
    /// placeables' that are on. The creatures' controllers are not in the mask, and the creature's own shapes, which
    /// the exe leaves out by its id, are not in this scene.
    pub fn controller_extents_overlap(&self, feet: [f32; 3], radius: f32, height: f32, above: f32) -> bool {
        self.0.collision.read().is_ok_and(|c| {
            c.overlaps_capsule(
                feet,
                radius,
                height,
                above,
                paragon_core::world::placement::EXTENTS_MASK,
            )
        })
    }

    /// The boxes of the placeables `wanted` names that a creature's capsule at `feet` overlaps, each grown by `margin`
    /// on every half extent, as (script object, box number) pairs: the two shapes the trigger report pairs with a
    /// controller (`CPhysicsTriggerReport::OnTrigger` 0x007E96B0, paragon_core's `traps`), a placeable's own boxes with
    /// no margin and their trigger twins with `TRIGGER_MARGIN` (`PhysicsActor::CreateTriggerShapes` 0x00820120,
    /// `MakeTriggerBoxShapeDesc` 0x0081C9B0: the box at its pose, its half extents grown). A box counts where the mask
    /// its shapes hold now has `PLACEABLE_MASK`: the one `SetCollisionBlocking` (0x0074D350) last wrote over every
    /// shape of the placeable, twins included, else the box's own (`PhysicsActor::SetGroupsMask` 0x0081E5F0), so an
    /// open door or a removed dead placeable (Items alone) is met by no report; and only while the placeable's shapes
    /// are in the scene. The capsule is the creature's vertical one about its controller's centre. Boxes only: a
    /// placeable's spheres, capsules and meshes, which the report's first half also meets, are not asked (the twins are
    /// boxes alone).
    pub fn box_overlaps(
        &self,
        capsule: paragon_core::world::placement::Controller,
        feet: [f32; 3],
        margin: f32,
        wanted: &dyn Fn(u32) -> bool,
    ) -> HashSet<(u32, u32)> {
        use paragon_core::game::traps::PLACEABLE_MASK;
        use paragon_core::physics::physics_actor::{shape_groups_mask, trigger_twin_half_extents};
        let mut found = HashSet::new();
        let Ok(props) = self.0.props.lock() else {
            return found;
        };
        let creature = controller_geometry(paragon_core::world::placement::Placed {
            controller: capsule,
            feet: CoreVec3::from_array(feet),
        });
        for prop in props.values().filter(|p| p.on && wanted(p.owner)) {
            for (number, b) in (0u32..).zip(&prop.boxes) {
                if shape_groups_mask(b.own, prop.written) & PLACEABLE_MASK == 0 {
                    continue;
                }
                let (_, rotation, centre) = (prop.placed * b.node * b.local).to_scale_rotation_translation();
                let twin = Geometry::Box {
                    centre: centre.to_array(),
                    rotation: rotation.to_array(),
                    half_extents: trigger_twin_half_extents(b.half_extents.core(), margin).to_array(),
                };
                if twin.overlaps(creature) {
                    found.insert((prop.owner, number));
                }
            }
        }
        found
    }

    /// A physics particle's sphere swept from `from` to `to` through the scene: its centre at the touch and the touch's
    /// own normal, as the actor's contact gives it (the sweep's hit, `SweepHit::normal`; #363 item 11, where a second
    /// ray after the touch could miss and leave the normal up). A sphere already touching where it starts is held
    /// there: the sweep drops a touch at its start (PhysX's `CollideGeoms`, #246), so the start is asked apart, and its
    /// normal is up (inferred: what PhysX 2.8 reports for a body starting in contact is unread). This scene answers
    /// queries and simulates nothing, so the particle's actor (CreatePhysicsActor 0x00554080) is this sweep each step.
    pub fn particle_sweep(&self, from: [f32; 3], to: [f32; 3], radius: f32) -> Option<([f32; 3], [f32; 3])> {
        let collision = self.0.collision.read().ok()?;
        let motion = Vec3::from_array(to) - Vec3::from_array(from);
        let hit = collision.sweep_static(from, radius, motion.to_array())?;
        let centre = Vec3::from_array(from) + motion * hit.t;
        Some((centre.to_array(), hit.normal))
    }

    /// Whether a physics particle's sphere touches something where it is: born on the ground, it lands at once.
    pub fn particle_touches(&self, at: [f32; 3], radius: f32) -> bool {
        self.0
            .collision
            .read()
            .is_ok_and(|c| c.sweep_static(at, radius, [0.0; 3]).is_some())
    }

    /// A splat's probe of the ground under a point (SpawnSplat 0x005405E0): the segment from z + 2.0 to z - 1.75 under
    /// mask 0x20, else a ray from z + 3.0 straight down. The height met.
    pub fn splat_ground(&self, at: [f32; 3]) -> Option<f32> {
        let [x, y, z] = at;
        self.first_cast([x, y, z + 2.0], [x, y, z - 1.75], PARTICLE_MASK)
            .or_else(|| self.first_cast([x, y, z + 3.0], [x, y, z - SPLAT_RAY], PARTICLE_MASK))
            .map(|hit| hit.point[2])
    }

    /// How far along the segment the closest hit of the level's and the placeables' shapes under the walkers' mask
    /// ([`WALK_MASK`], 0x2011134 for IsSegmentClearExceptMover's flag 0, 0x0067D03A) is met; none where it meets
    /// nothing (the scene's closest-hit ray, slot 0x10 at 0x0067D0A9). The creatures' controllers are the caller's.
    pub fn segment_hit_distance(&self, from: [f32; 3], to: [f32; 3]) -> Option<f32> {
        self.first_cast(from, to, WALK_MASK).map(|h| h.distance)
    }

    /// Part of `CCArea::IsSegmentClearExceptMover` (0x0067CFA0): its creatures-excluded flag set, the ray of
    /// GetSafeLocation's reachable flag (0x0073E59D) and the segment `FanSearch` (0x0073DF70) casts from the start to a
    /// candidate (called at 0x0073E1DC and 0x0073E2C9, DAOLib dev/PATHFINDING.md :654): both ends lifted by
    /// [`paragon_core::world::placement::RAY_LIFT`] (0x0067D030), the closest hit of the level's and the placeables'
    /// shapes under [`SAFE_FLAG_MASK`] (0x0067D038) blocks it. The mover's own controller, the one hit that passes
    /// (0x0067D0C9), is in no mask that leaves creatures out.
    pub fn segment_clear_except_creatures(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        let lift = |[x, y, z]: [f32; 3]| [x, y, z + paragon_core::world::placement::RAY_LIFT];
        self.first_cast(lift(from), lift(to), SAFE_FLAG_MASK).is_none()
    }

    /// `CCArea::LineOfSight` (0x0067C3F0) as the script commands CheckLineOfSightObject/Vector use it (DAOLib
    /// dev/script_commands/math.md): the closest hit of the ray under mask 0x24 decides, as
    /// [`paragon_core::game::combat::attack::line_of_sight::line_of_sight_passes`] says, with no object ignored
    /// (CHECKLINEOFSIGHTOBJECT 0x00668DB0 passes -1). None: seen (0x0067C4AB). Creatures are outside the mask.
    pub fn line_of_sight(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        let Some(hit) = self.first_cast(from, to, SIGHT_MASK) else {
            return true;
        };
        paragon_core::game::combat::attack::line_of_sight::line_of_sight_passes(
            hit.bits0 & 0x4 != 0,
            self.owner_of(&hit),
            paragon_core::scripting::value::OBJECT_INVALID,
        )
    }

    /// The placeable a hit's shape belongs to, with whether it blocks sight; none for the level's shapes or one whose
    /// owner is not known.
    fn owner_of(&self, hit: &Hit) -> Option<(u32, bool)> {
        let prop = hit.prop?;
        self.0
            .props
            .lock()
            .ok()
            .and_then(|o| o.get(&prop).map(|p| (p.owner, p.blocks_sight)))
    }

    /// The explore camera's sweep (0x006490B0 over SweepCapsule 0x0082F600, DAOLib dev/COLLISION.md section 6): a
    /// capsule of `radius` 0.1 m tall in z moved from `from` to `to` under `mask`; where it first touches the level's
    /// shapes or the placeables' that are on, the point the engine makes of the hit (contact plus normal times the
    /// radius: the centre of the part of the capsule that touched), `from` where it overlaps there.
    pub fn camera_sweep(&self, from: [f32; 3], to: [f32; 3], radius: f32, mask: u32) -> Option<[f32; 3]> {
        const HEIGHT: f32 = 0.1;
        self.0
            .collision
            .read()
            .ok()?
            .sweep_capsule(from, to, radius, HEIGHT, mask)
    }

    /// Whether a ray between two points meets nothing under `mask` (0x00648DA0 with no radius).
    pub fn ray_clear(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> bool {
        self.first_cast(from, to, mask).is_none()
    }

    /// Whether a sphere at `at` meets nothing under `mask`, the level's shapes and the placeables' that are on
    /// (`World::OverlapSphereNearest` 0x006493E0 over the scene's slot +0x30, `PhysicsScene::OverlapSphere` 0x0082E980,
    /// which has no second mesh test).
    pub fn sphere_clear(&self, at: [f32; 3], radius: f32, mask: u32) -> bool {
        self.0
            .collision
            .read()
            .is_ok_and(|c| !c.overlaps_sphere(at, radius, mask))
    }

    fn first_cast(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> Option<Hit> {
        self.0.collision.read().ok()?.cast(from, to, mask)
    }

    /// An arrow's static ray (0x007E8C10): the closest shape under `mask` between two points, what it struck as
    /// [`paragon_core::game::combat::projectile::struck_by_static_ray`] classifies it (0x00648B70); none where it meets
    /// nothing or a hit of neither kind. A wall's surface is the level actor record's sound (0x0081C4F0). A placeable's
    /// shape takes its owner object's +0x2F0 (0x005429C0), the model's sound material, which the scene's hit now
    /// carries (`Hit::sound`); that the first top node is the model's is `inferred`.
    pub fn arrow_ray(
        &self,
        from: [f32; 3],
        to: [f32; 3],
        mask: u32,
    ) -> Option<([f32; 3], paragon_core::game::combat::projectile::Struck)> {
        let hit = self.first_cast(from, to, mask)?;
        let owner = self.owner_of(&hit).map(|(owner, _)| owner);
        paragon_core::game::combat::projectile::struck_by_static_ray(hit.bits0, owner, hit.sound)
            .map(|struck| (hit.point, struck))
    }

    #[cfg(feature = "remote")]
    /// The first thing a ray meets under a mask (debugging: the remote control's `paragon/sight`).
    pub fn first_hit(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> Option<Hit> {
        self.first_cast(from, to, mask)
    }

    /// What the cursor's ray meets from `eye` along `direction` (CastCursorRay 0x0070B590 over `World::Raycast`
    /// 0x006497A0): every shape [`CURSOR_MASK`] meets, nearest first (the qsort's comparator,
    /// `World::CompareHitsByCameraDistance` 0x0070B1A0, orders by the squared distance from the camera), each with the
    /// script object its placeable belongs to (none for the level's). Raycast's keep rule is core's
    /// [`paragon_core::input::pick::raycast`]: one hit for each object unless either is in the selection group (the
    /// selection-volume flag is set), level shapes carrying no id and all kept, and at most 32.
    /// INFERRED (#169): PhysX reports its hits in its own order, and the one kept of an object's several is taken here
    /// as its nearest; and a face seen from its back is no hit (`cast_all_front`: an explore camera inside a blocking
    /// volume meets none of its faces, as the game's ray does not).
    pub fn cursor_hits(&self, eye: [f32; 3], direction: [f32; 3]) -> Vec<(Hit, Option<u32>)> {
        let Ok(c) = self.0.collision.read() else {
            return Vec::new();
        };
        // The ray's reach is unbounded: `RaycastAllRay` (0x0082E830) passes maxDist as the float at 0x00AF0D18
        // (0x0082E913), which is FLT_MAX (bytes ff ff 7f 7f in the exe's .rdata); the segment's end is [`REACH`] out,
        // past any level.
        let to: [f32; 3] = std::array::from_fn(|i| eye[i] + direction[i] * REACH);
        let props = self.0.props.lock().ok();
        let met = c
            .cast_all_front(eye, to, CURSOR_MASK, CURSOR_HITS * 4)
            .into_iter()
            .map(|hit| {
                let owner = hit
                    .prop
                    .and_then(|p| props.as_ref().and_then(|o| o.get(&p).map(|prop| prop.owner)));
                (hit, owner)
            });
        // CastCursorRay passes the selection-volume flag (`PUSH 0x1` at 0x0070B662).
        paragon_core::input::pick::raycast(met, CURSOR_HITS, true, |(hit, owner)| (*owner, hit.bits0))
    }

    /// The scene's half of `World::RaycastObjectIds` (0x00648FC0 over `RaycastAllSegment`, slot 0x18): each object
    /// whose shape the segment meets under `mask`, with how far along it (`Hit::distance`) and the object's id, one for
    /// each object (the id appended only where `VectorIndexOf` does not find it, 0x00648FC0); level shapes carry no id
    /// and give none. The scene's own order is PhysX's; the nearest comes first here. The creatures' shapes are the
    /// host's other half (input/controls.rs `CreatureShapes`).
    pub fn object_ids(&self, from: [f32; 3], to: [f32; 3], mask: u32) -> Vec<(f32, u32)> {
        let Ok(c) = self.0.collision.read() else {
            return Vec::new();
        };
        let props = self.0.props.lock().ok();
        let mut out: Vec<(f32, u32)> = Vec::new();
        for hit in raycast_all_segment(&c, from, to, mask, OBJECT_IDS_HITS) {
            let owner = hit
                .prop
                .and_then(|p| props.as_ref().and_then(|o| o.get(&p).map(|prop| prop.owner)));
            if let Some(owner) = owner.filter(|owner| !out.iter().any(|(_, id)| id == owner)) {
                out.push((hit.distance, owner));
            }
        }
        out
    }

    /// What a sound's ray meets (`SoundOcclusionCache::Query` 0x00A2C700: `World::CollectRayHits` 0x00648BD0 under mask
    /// 0x1024): every shape between the two points, nearest first, each with the script object its placeable belongs to
    /// (none for the level's). INFERRED (#169): single-sided faces, as [`Ground::cursor_hits`]'s ray (the same scene
    /// query).
    ///
    /// `CollectRayHits` forwards to the current scene's slot 0x18, `PhysicsScene::RaycastAllSegment` (0x0082E420), as
    /// `RaycastObjectIds` does, and with no scene casts nothing (0x00648BD7). A segment too short for that function to
    /// cast ([`raycast_all_segment_casts`]) therefore meets nothing. The query's flag of 1 (0x00A2C845, passed through
    /// at 0x00648BE2) is the report's +0x30 (`RaycastReportAll::RaycastReportAll` 0x008220C6), which has
    /// `RaycastReportAll::onHit` (0x00828612) work out each hit's edge angle ([`daolib_sys::Hit::edge_angle`]).
    pub fn sound_ray(&self, from: [f32; 3], to: [f32; 3]) -> Vec<(Hit, Option<u32>)> {
        let Ok(c) = self.0.collision.read() else {
            return Vec::new();
        };
        if !raycast_all_segment_casts(from, to) {
            return Vec::new();
        }
        let props = self.0.props.lock().ok();
        c.cast_all_front(from, to, 0x1024, SOUND_RAY_HITS)
            .into_iter()
            .map(|hit| {
                let owner = hit
                    .prop
                    .and_then(|p| props.as_ref().and_then(|o| o.get(&p).map(|prop| prop.owner)));
                (hit, owner)
            })
            .collect()
    }

    /// `CCArea::WalkLine` (0x00685920; DAOLib dev/PATHFINDING.md section 1): the segment from `from` to `to` and its
    /// two parallels half of `radius` to either side, each tested by 0x00685790; clear only where all three are, the
    /// first that fails ending it. RequestPath's last fallback (0x0073EEFF) gives the stamp radius max(0.6 x
    /// PersonalSpace, 0.1) (the controller's +4: the sides about 0.3 x PersonalSpace out) and the lift
    /// [`WALK_SEGMENT_LIFT`](paragon_core::ai::pathfinding::placement::WALK_SEGMENT_LIFT); `UpdateController`'s move of
    /// a creature with no controller (0x006B6880) its appearance's radius and its height. The side offset is the
    /// flattened direction made unit (`Vector4::Normalized` 0x00451A30) turned to (-dy, dx), times `radius`, divided by
    /// 2.0 (0x004D47E0 with 0x00AE1998).
    ///
    /// A segment is `CCArea::WalkSegment`'s ([`walk_segment`], 0x00685790) raised by `lift`, WalkLine's fourth
    /// argument, and climbing `clearance` at most, the area grid's (`GetGridClearance` 0x0067C950). This scene gives it
    /// its two answers: GroundHeight (0x00685430, [`Ground::ground_height`]) and the cast of 0x006851D0,
    /// `RaycastAllSegment` (PhysicsScene slot 6, 0x0082E420) under the groups filter AND 0x24 (0x00828400), the level's
    /// static geometry and the placeables (a shut door's shapes; an open one's are Items only, DAOLib
    /// dev/COLLISION.md), as the eye-to-eye ray's: any hit answers 0 and fails it, and a segment too short to cast
    /// ([`raycast_all_segment`]) meets nothing.
    pub fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool {
        let side = {
            let CoreVec3 { x, y, .. } = Vec3::new(to.x - from.x, to.y - from.y, 0.0).core().normalized();
            // Divided by the 2.0 at 0x00AE1998 (0x004D47E0).
            Vec2::new(x, y).perp() * radius / 2.0
        };
        [Vec2::ZERO, side, -side].into_iter().all(|o| {
            walk_segment(
                (from + o.extend(0.0)).to_array(),
                (to + o.extend(0.0)).to_array(),
                lift,
                clearance,
                |at| self.ground_height(at).map(|h| h.point[2]),
                |start, end| {
                    self.0
                        .collision
                        .read()
                        .is_ok_and(|c| raycast_all_segment(&c, start, end, SIGHT_MASK, 1).is_empty())
                },
            )
        })
    }

    /// The room a creature stands in (see the module), cast once while it stays where it is; none for an object in no
    /// area. The ray starts the object's `GetHeight(0)` above it (`UpdateRoom` 0x00695DA5,
    /// [`paragon_core::world::objects::get_height`]: a placeable has a model where its type names one, as the level
    /// draws it). `CCObject::UpdateRoom` (0x00695D70) casts it only for an object in an area (its slot 0xA0,
    /// `CCObject::GetArea` 0x00695CD0: the object its +0x254 names, as an area); one in none gets no room (0x00695D8E,
    /// `SetRoom(0)`).
    pub fn room_of(&self, world: &paragon_core::world::World, id: u32) -> Option<i32> {
        let o = world.get(id)?;
        let place = world.place(id)?;
        // 0x00695D8C `TEST EDI, EDI`: no area, no room.
        world
            .get(place.area)
            .filter(|a| a.kind == paragon_core::world::state::object::ObjectType::Area)?;
        let at = place.position;
        let mut kept = self.0.rooms.lock().ok()?;
        if let Some(&(was, room)) = kept.get(&id)
            && was == at
        {
            return Some(room);
        }
        let height = self.0.install.as_deref().map_or(0.0, |install| {
            let data = InstallData::new(install, None);
            let has_model = o.kind != paragon_core::world::state::object::ObjectType::Placeable
                || crate::world::area::placeable_model(install, &o.resref).is_some();
            paragon_core::world::objects::get_height(world, &data, id, has_model)
        });
        let CoreVec3 { x, y, z } = at;
        let room = self.room_at([x, y, z + height]);
        kept.insert(id, (at, room));
        Some(room)
    }

    /// The room of a point (as [`Ground::room_of`] casts it for a creature), uncached: for a figure with no script
    /// object. `IAreaLayout::RoomAt` (0x005D1E00): the first hit of the ray (a placeable's shape skipped) whose room id
    /// the area's room list holds (`GetRoomById` 0x005CFAF0: the rooms, or a chunked area's chunks, its load made from
    /// the layout's list, whether or not a room's `.rml` was read), else the layout chunk (`GetLayoutChunk`
    /// 0x005CA100), whose id is [`paragon_core::world::rooms::LAYOUT_CHUNK`]. Always a room.
    pub fn room_at(&self, at: [f32; 3]) -> i32 {
        let hits = self.0.collision.read().map(|c| c.room_hits(at)).unwrap_or_default();
        paragon_core::world::rooms::room_from_hits(&hits, &|room| self.0.room_masks.contains_key(&room))
    }

    /// Each room's `sees` and `connects` (rooms.rs).
    pub fn room_lists(&self) -> (&HashMap<i32, Vec<i32>>, &HashMap<i32, Vec<i32>>) {
        (&self.0.sees, &self.0.connects)
    }

    /// A chunked (terrain) area: every cell is in view (rooms.rs).
    pub fn chunked(&self) -> bool {
        self.0.chunked
    }

    /// The room test of the area query (0x00685B50): the second creature stands in the first's room or one it sees; the
    /// first in no room sees no one.
    ///
    /// The query tests the candidate's own bits (room +0x278) against the perceiver room's visible mask (+0x288)
    /// through 0x0067A3C0, and a candidate in no room (+0x41C null) never passes (0x00685B50). In a chunked (terrain)
    /// area every room is a terrain chunk whose masks are all ones, so any two creatures that each stand in a chunk
    /// pass (#240); a level whose list has no rooms has everyone in the layout chunk, whose masks are all ones too. The
    /// masks are the ones the load built ([`paragon_core::world::rooms::build_room_masks`]).
    pub fn views(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        let Some(from) = self.room_of(world, a) else {
            return false;
        };
        let Some(to) = self.room_of(world, b) else { return false };
        self.seen_from(from).intersects(self.own_of(to))
    }

    /// A room's own mask (room +0x278, the half `CRoom::SeesRoom` 0x00A285D0 tests of the room seen), as the load built
    /// it ([`paragon_core::world::rooms::RoomMasks::of`]): none for a room the layout does not hold.
    pub fn own_of(&self, room: i32) -> paragon_core::world::rooms::RoomMask {
        RoomMasks::of(&self.0.room_masks, room).own
    }

    /// The rooms a room sees, as its mask holds them (room +0x288, the half `KDCreatureBranch::Set` 0x0067F960 keeps of
    /// what `KDCreatureBranch::GetNodeMasks` 0x0067E420 hands it, and the half a query of the creature tree is made
    /// with), as the load built it ([`paragon_core::world::rooms::RoomMasks::of`]).
    pub fn seen_from(&self, room: i32) -> paragon_core::world::rooms::RoomMask {
        RoomMasks::of(&self.0.room_masks, room).seen
    }

    /// [`Ground::seen_from`] a creature's room as it stands now
    /// ([`paragon_core::world::area::creature_tree::RoomsSeen`]); no room for a creature in none (`GetNodeMasks`
    /// 0x0067E499).
    pub fn rooms_seen(&self, world: &paragon_core::world::World, id: u32) -> paragon_core::world::rooms::RoomMask {
        self.room_of(world, id)
            .map_or_else(Default::default, |room| self.seen_from(room))
    }

    /// The room walk the newcomer scan asks of a hostile candidate (0x006B8540, at 0x006B88B5-0x006B88C8): where the
    /// perceiver's room number (room +0x14) differs from the candidate's (+0x150), 0x00687EC0(perceiver's room, the
    /// candidate's number) must pass ([`crate::world::rooms::room_test`], `blocked` saying the registered doors between
    /// two rooms all block sight), or the candidate is skipped (unless the party's tracking has it). True in a chunked
    /// area (a chunk's slot 0x54 is `mov al, 1`, 0x00722AE0) and in one room (a level whose list has no rooms has
    /// everyone in the layout chunk). A creature in no room is [`Ground::views`]' to refuse.
    pub fn walks(
        &self,
        world: &paragon_core::world::World,
        a: u32,
        b: u32,
        blocked: &dyn Fn(i32, i32) -> bool,
    ) -> bool {
        if self.0.chunked {
            return true;
        }
        let (Some(from), Some(to)) = (self.room_of(world, a), self.room_of(world, b)) else {
            return true;
        };
        let graph = crate::world::rooms::Graph {
            sees: &self.0.sees,
            connects: &self.0.connects,
        };
        from == to || crate::world::rooms::room_test(&graph, blocked, from, to)
    }

    /// A placeable's shapes in the scene, turned `turn` about its place, on or off, each keeping its own mask; its
    /// owner (the script object `owner`), whether it blocks sight and its boxes ([`prop_boxes`]) are kept for the rays'
    /// owners and the trigger report. The prop's number, none for no shapes.
    pub fn add_placeable(
        &self,
        owner: u32,
        phy: &[u8],
        mmh: &[u8],
        position: [f32; 3],
        turn: [f32; 4],
        on: bool,
        blocks_sight: bool,
    ) -> Option<u32> {
        let mut c = self.0.collision.write().ok()?;
        let prop = c.add_prop(phy, mmh, position, turn)?;
        c.set_prop_enabled(prop, on);
        let keys = c.prop_nodes(prop);
        let boxes = prop_boxes(phy, mmh, &keys);
        if let Ok(mut props) = self.0.props.lock() {
            props.insert(
                prop,
                Prop {
                    owner,
                    blocks_sight,
                    placed: Affine3A::from_rotation_translation(Quat::from_array(turn), Vec3::from_array(position)),
                    boxes,
                    written: None,
                    on,
                    kinematic: kinematic_nodes_of(phy, &keys),
                },
            );
        }
        Some(prop)
    }

    /// Puts a placeable's shapes in the scene as `shapes` says (`CCPlaceable::SetCollisionBlocking` 0x0074D350 and a
    /// placeable's activity, [`Shapes::in_scene`] and [`Shapes::written_mask`]), in the collision scene and in what the
    /// trigger report asks alike; `model` is its `.phy` and `.mmh`, whose physics object's groups mask a blocking
    /// door's shapes get ([`daolib_sys::physics_object_get_groups_mask`]).
    pub fn apply_shapes(&self, prop: u32, shapes: Shapes, model: Option<&(Vec<u8>, Vec<u8>)>) {
        let written =
            shapes.written_mask(|| model.map_or(0, |(phy, mmh)| daolib_sys::physics_object_get_groups_mask(phy, mmh)));
        if let Ok(mut c) = self.0.collision.write() {
            c.set_prop_enabled(prop, shapes.in_scene());
            // The collision scene's 0 is "each shape its own".
            c.set_prop_mask(prop, written.unwrap_or(0));
        }
        if let Ok(mut props) = self.0.props.lock()
            && let Some(p) = props.get_mut(&prop)
        {
            p.on = shapes.in_scene();
            p.written = written;
        }
    }

    /// `PhysicsScene::IsStaticPhysicsLoaded` (0x0082D7E0, the scene's slot 0x94): whether the level's static physics is
    /// in the scene.
    pub fn is_static_physics_loaded(&self) -> bool {
        self.0.static_physics
    }

    /// The trees' static actors (`SpeedTreeInstance::CreatePhysicsActor`, 0x005313E0; see
    /// [`crate::render::trees::TreeActors`]), each collision object a shape at mask 0x01001020 that the controller, the
    /// camera's pull-in (mask 0x1024) and the walk-height rays (0x2011134) meet. The shapes added. Which scene takes
    /// them is [`attach_to_physics_scene`]'s.
    pub fn add_trees(&self, trees: &[TreeActor]) -> usize {
        self.0.collision.write().map_or(0, |mut c| c.add_trees(trees))
    }

    /// The nodes a placeable's kinematic shapes hang under, each by its `.phy` name and its scene key
    /// ([`KinematicNode`]).
    pub(crate) fn kinematic_nodes(&self, prop: u32) -> Vec<KinematicNode> {
        self.0
            .props
            .lock()
            .ok()
            .and_then(|props| props.get(&prop).map(|p| p.kinematic.clone()))
            .unwrap_or_default()
    }

    /// A placeable's kinematic shapes under `node` (lower case) put where the node now is in the model
    /// (`Collision::set_prop_node_pose`), its boxes' trigger twins with them: a twin is a shape of its box's actor
    /// (`CreateTriggerShapes` 0x00820120), which `PhysicsActor::SetGlobalPose` (0x0081E860) moves whole.
    pub fn set_node_pose(&self, prop: u32, node: &str, turn: Quat, at: Vec3) {
        if let Ok(mut c) = self.0.collision.write() {
            c.set_prop_node_pose(prop, node, turn.to_array(), at.to_array());
        }
        if let Ok(mut props) = self.0.props.lock()
            && let Some(p) = props.get_mut(&prop)
        {
            for b in p.boxes.iter_mut().filter(|b| b.follows.as_deref() == Some(node)) {
                b.node = Affine3A::from_rotation_translation(turn, at);
            }
        }
    }

    /// `Combat::LineOfSight`'s ray (0x0067C750 over `CCArea::LineOfSightRaised` 0x0067C610 and `CCArea::LineOfSight`
    /// 0x0067C3F0, DAOLib dev/COMBAT.md; its ends and mask
    /// `paragon_core::game::combat::attack::line_of_sight::SightRay`'s): the closest hit under `mask` (0x24 at a
    /// creature or an area transition, 4 at another placeable) between the ends as given blocks, unless it is a
    /// placeable that is `ignore` (the target) or does not block sight (not a door or base type 8), or lies within 0.1
    /// m of `end` (the target's unraised point,
    /// [`paragon_core::game::combat::attack::line_of_sight::line_of_sight_raised`]). Clear with no hit.
    pub fn attack_sight(&self, from: [f32; 3], to: [f32; 3], ignore: u32, end: [f32; 3], mask: u32) -> bool {
        let Some(hit) = self.first_cast(from, to, mask) else {
            return true;
        };
        let passes = paragon_core::game::combat::attack::line_of_sight::line_of_sight_passes(
            hit.bits0 & 0x4 != 0,
            self.owner_of(&hit),
            ignore,
        );
        let point = CoreVec3::from_array;
        paragon_core::game::combat::attack::line_of_sight::line_of_sight_raised(passes, point(hit.point), point(end))
    }

    /// Whether one creature sees another (0x0067C530): the ray between their eyes, each
    /// [`paragon_core::game::combat::perception::EYE_HEIGHT`] above its place, is clear.
    pub fn sees(&self, world: &paragon_core::world::World, a: u32, b: u32) -> bool {
        let (Some(a), Some(b)) = (world.place(a), world.place(b)) else {
            return true;
        };
        let eye = |p: [f32; 3]| [p[0], p[1], p[2] + paragon_core::game::combat::perception::EYE_HEIGHT];
        self.ray_clear(eye(a.position.to_array()), eye(b.position.to_array()), SIGHT_MASK)
    }
}

/// `IAreaLayout::RoomAt`'s choice (0x005D1E00) among the ray's candidate hits' room ids, in order: the first the area's
/// room list holds (`known`'s keys; an empty list holds every hit's, see [`Ground::room_at`]), else the layout chunk.
/// `Physics::PhysicsScene::RaycastAllSegment` (0x0082E420): every shape under `mask` the segment from `from` to `to`
/// meets, cast from `from` along the segment's unit direction as far as its length (0x0082E4FD-0x0082E5CE), nearest
/// first and at most `capacity`. A segment [`raycast_all_segment_casts`] refuses casts nothing and meets nothing
/// (0x0082E4BD-0x0082E4C4).
fn raycast_all_segment(c: &Collision, from: [f32; 3], to: [f32; 3], mask: u32, capacity: usize) -> Vec<Hit> {
    if !raycast_all_segment_casts(from, to) {
        return Vec::new();
    }
    c.cast_all(from, to, mask, capacity)
}

/// Each room's number and the rooms it sees and opens onto: the layout's room list (`<level>.arl`) gives each room's
/// number and its definition, whose EnvRoomVisibilityList and EnvRoomConnectivityList name rooms by those numbers
/// (core's level.h, `Room`).
type RoomLists = (HashMap<i32, Vec<i32>>, HashMap<i32, Vec<i32>>);

/// The room files `EC::ChunkManager::LoadInteriorRooms` (0x005C8F90) reads: for each room of the layout's list, in
/// order, the file named by the room's name lowercased (`CResRef::FromWString` 0x00A2A2B0) with `.rml` after it
/// (0x005C9089), read by `CRoom::LoadRml` (0x005D3750, the room's slot 0xC at 0x005C90CE). A room whose file is
/// missing keeps its place in the layout: `LoadRml` answers false (0x005D3805) and the caller tests the room's load
/// state alone after the call (0x005C90D0), then stores the room (0x005C90F3). So the room has its own bit and lists
/// no room: here it has an index and no entry. The masks are built once every room is
/// made (`BuildRoomMasks` 0x005C87F0 at 0x005C9127), and a layout of no rooms builds none (0x005C9018).
///
/// Left: the room deleted where its load state (+0x264) is 3 (0x005C90D0-0x005C90FF). The constructor leaves 2
/// (0x005D36EB); 3 is stored by `CRoom::TakeInObjects` alone (0x005D2AC5), for a room with placements none of which
/// was placed, and that is called by `CRoom::Load` (0x005D2F00, three arguments) and `CRoom::Update` (0x005D2E60,
/// two) alone. Between the constructor and the test run the room's slot 8, called with no argument (0x005C8E0C) and
/// before the room has a placement, and `LoadRml`, which calls neither and writes no state: the state is never 3
/// there.
fn room_visibility(install: &Index, layout: &daolib_sys::LevelLayout) -> RoomLists {
    let mut sees = HashMap::default();
    let mut connects = HashMap::default();
    for (id, file) in &layout.rooms {
        if let Ok(room) = install
            .read(&paragon_core::world::rooms::interior_room_file(file))
            .and_then(|bytes| daolib_sys::Room::parse(&bytes))
        {
            sees.insert(
                *id,
                room.sees().into_iter().filter_map(|n| i32::try_from(n).ok()).collect(),
            );
            connects.insert(
                *id,
                room.connects()
                    .into_iter()
                    .filter_map(|n| i32::try_from(n).ok())
                    .collect(),
            );
        }
    }
    (sees, connects)
}

/// Each placeable's shapes in the scene, a door's switched by its state. All again where the scene is new (an area
/// entered). Read over the rules (the hero's area, the placeables); the scene is written through its own lock.
pub(crate) fn placeable_shapes(
    world: &World,
    install: Res<crate::world::level::Install>,
    ground: Option<Res<Ground>>,
    mut added: Local<HashMap<u32, (u32, Shapes)>>,
    mut models: Local<HashMap<(i32, String), Option<Arc<(Vec<u8>, Vec<u8>)>>>>,
    mut scene: Local<std::sync::Weak<GroundScene>>,
) {
    if !crate::scripting::rules::has_rules(world) {
        return;
    }
    let w = crate::scripting::rules::rules(world);
    // The area's one scene, whatever static physics it holds.
    let Some(ground) = &ground else { return };
    let ground: &Ground = ground;
    if ground.replaces(&mut scene) {
        added.clear();
    }
    let hero_area = w.place(w.hero()).map(|h| h.area);
    // A placeable destroyed takes its shapes with it (#296: the Alienage's gate, removed when dead; a bricked wall
    // DestroyObject takes): its prop out of the scene once the object is gone. INFERRED (#169): the deleting destructor
    // (0x007515B0) and the area's remove (0x00697060) are not read for the physics object's release; that a destroyed
    // object blocks nothing is taken as given.
    let gone: Vec<u32> = added.keys().copied().filter(|&id| w.get(id).is_none()).collect();
    for id in gone {
        if let Some((prop, ..)) = added.remove(&id)
            && prop != u32::MAX
        {
            ground.apply_shapes(prop, Shapes::Off, None);
        }
    }
    let data = InstallData::new(&install.0, None);
    for id in w.ids() {
        let (Some(o), Some(place), Some(appearance)) =
            (w.get(id), w.place(id), w.model_state(id).map(|m| m.appearance))
        else {
            continue;
        };
        if o.kind != paragon_core::world::state::object::ObjectType::Placeable
            || appearance <= 0
            || Some(place.area) != hero_area
        {
            continue;
        }
        // A bag whose corpse has decayed has a model now: its shapes are asked for again, once (a corpse model
        // already tried, with or without a .phy, is not asked again).
        let corpse = crate::world::level::drawing::corpse_model_of(&install.0, w.placeable(id));
        if let Some(model) = &corpse
            && added.get(&id).is_some_and(|a| a.0 == u32::MAX)
            && !models.contains_key(&(appearance, model.clone()))
        {
            added.remove(&id);
        }
        let Some(shapes) = shapes_now(w, &data, &install.0, id, appearance) else {
            continue;
        };
        // Where its state's animation puts a kinematic shape (a door's leaf, a secret doorway's sliding wall) is
        // `kinematic_shapes`' to follow.
        match added.get(&id).copied() {
            Some((_, was)) if was == shapes => continue,
            Some((prop, _)) => {
                // The model its shapes were made from, kept since.
                let model = models
                    .get(&(appearance, corpse.clone().unwrap_or_default()))
                    .and_then(|m| m.as_deref());
                ground.apply_shapes(prop, shapes, model);
                added.insert(id, (prop, shapes));
                continue;
            }
            None => {}
        }
        // The model: the appearance's, or a decayed corpse's bag's, which the appearance leaves empty
        // (`level::corpse_model_of`, 0x0074CB80): its Items box (plc_corpsehmn_01_0, 0x81000001) is the bag's.
        let phy = models
            .entry((appearance, corpse.clone().unwrap_or_default()))
            .or_insert_with(|| {
                let model = match corpse {
                    Some(model) => model,
                    None => install
                        .0
                        .table_cell("placeable_types.gda", appearance, "ModelName")
                        .ok()?
                        .text()?
                        .to_owned(),
                }
                .to_ascii_lowercase();
                (!model.is_empty())
                    .then(|| model_shapes(&install.0, &model))
                    .flatten()
                    .map(Arc::new)
            })
            .clone();
        let Some(phy) = phy else {
            // No shapes: it never blocks (dev/COLLISION.md section 2). Not asked again.
            added.insert(id, (u32::MAX, Shapes::Own));
            continue;
        };
        // Its facing about z, as GetFacing has it (0 along +y).
        let turn = Quat::from_rotation_z(place.facing().to_radians()).to_array();
        let blocks_sight = blocks_sight(&install.0, appearance);
        match ground.add_placeable(
            id,
            &phy.0,
            &phy.1,
            place.position.to_array(),
            turn,
            shapes.in_scene(),
            blocks_sight,
        ) {
            Some(prop) => {
                ground.apply_shapes(prop, shapes, Some(&phy));
                added.insert(id, (prop, shapes));
            }
            None => _ = added.insert(id, (u32::MAX, Shapes::Own)),
        }
    }
}

/// A placeable's shapes in the scene as its state has them now (core's
/// [`placeable_shapes`](paragon_core::world::objects::placeables::placeable_shapes)); none for an object with no
/// activity.
///
/// A door's shapes follow `DoorBlocks` (0x0074BCC0: active, +0x2C5, and its state's BlockVis), which 0x0074E850
/// hands to `SetCollisionBlocking` (0x0074D350) for a door alone (+0x638 == 1); any other placeable keeps its `.phy`
/// mask in every state (DAOLib dev/PLACEABLES.md, 4add0c9; dev/COLLISION.md section 2). Whether it is a door is core's
/// one door test with the tables, as `UpdateDoorCollision` (0x0074E850) and the trigger report (0x007E979A) ask it:
/// the byte the host read at the template's load, else `placeable_types`' (`GetPlaceableBaseType` 0x0065EFC0); asked
/// without the tables, a door whose byte was not given kept its `.phy` mask open or shut, and its leaf held the walk at
/// its doorway (#580).
///
/// An inactive placeable of any kind is out of the walkers' way: seen in vanilla (#242, Eluvian, Ostagar's
/// pre100ip_tower_gate_closed, BaseType 5: the hero walks through it inactive, both from a save and after
/// SetObjectActive(FALSE) at run time, and stops at it active). Nothing on SetActive's path read so far (0x0074F200,
/// 0x00698CD0, 0x0069A950, 0x00696F50, 0x00695A90) touches the physics object, so how the shapes leave is inferred
/// (#169); the 0.5 s fade is not kept. A dead one, no door, of a type removed when dead has Items alone
/// (`SetCurrentHealth` 0x0074E8E0's `SetCollisionBlocking(0)`).
pub(crate) fn shapes_now(
    w: &paragon_core::world::World,
    data: &InstallData<'_>,
    install: &Index,
    id: u32,
    appearance: i32,
) -> Option<Shapes> {
    let activity = w.activity(id)?;
    Some(paragon_core::world::objects::placeables::placeable_shapes(
        w.placeable(id),
        activity,
        paragon_core::world::objects::door::is_door(w, Some(data), id),
        paragon_core::world::objects::door::door_blocks(w, Some(data), id),
        || {
            install
                .table_number("placeable_types.gda", appearance, "RemoveWhenDead")
                .is_ok_and(|n| n != 0.0)
        },
    ))
}

/// Each placeable's kinematic shapes (a `.phy` cobj's `MMHNodeCollisionObjType` 1: a door's leaf, Haven's sliding
/// wall) where their model nodes now are. The engine sets a kinematic actor to its node's world matrix, scale divided
/// out, on every node update (`ObjectNode::UpdateWorldTransform` 0x0055E9D0 -> `PhysicsActor::SetGlobalPose`
/// 0x0081E860), and `Object::UpdateTransforms` (0x00548ED0) runs the node tree as its state's animation moves it
/// (DAOLib dev/COLLISION.md section 2, "A kinematic actor follows its node"; #288). Here the drawn placeable's nodes of
/// those names, posed by its state's clips (doors.rs `placeable_looks`), give their pose in the model (relative to the
/// placeable's own place, as the shim composes it), sent when it moves: an open door's leaf no longer stands across its
/// doorway for the cursor's ray.
pub(crate) fn kinematic_shapes(
    ground: Option<Res<Ground>>,
    placeables: Query<(Entity, &crate::scripting::Draws, &GlobalTransform), With<crate::world::doors::PlaceableRest>>,
    ids: Query<&paragon_core::world::state::object_table::ObjectId>,
    children: Query<&Children>,
    nodes: Query<(&Name, &GlobalTransform)>,
    mut props: Local<HashMap<u32, Vec<KinematicNode>>>,
    mut sent: Local<HashMap<(u32, String), (Quat, Vec3)>>,
    mut scene: Local<std::sync::Weak<GroundScene>>,
) {
    // The area's one scene, whatever static physics it holds.
    let Some(ground) = &ground else { return };
    let ground: &Ground = ground;
    if ground.replaces(&mut scene) {
        props.clear();
        sent.clear();
    }
    let owned: HashMap<u32, u32> = match ground.0.props.lock() {
        Ok(props) => props.iter().map(|(&prop, p)| (p.owner, prop)).collect(),
        Err(_) => return,
    };
    for (entity, object, place) in &placeables {
        let Some(&prop) = ids.get(object.0).ok().and_then(|id| owned.get(&id.0)) else {
            continue;
        };
        let actors = props.entry(prop).or_insert_with(|| ground.kinematic_nodes(prop));
        if actors.is_empty() {
            continue;
        }
        let from = place.affine().inverse();
        for node in children.iter_descendants(entity) {
            let Ok((name, at)) = nodes.get(node) else { continue };
            let Some(key) = bound_actor(name.as_str(), actors) else {
                continue;
            };
            let (_, turn, offset) = (from * at.affine()).to_scale_rotation_translation();
            let entry = (prop, key.to_owned());
            if sent
                .get(&entry)
                .is_some_and(|(t, o)| t.dot(turn).abs() > 0.999_999 && o.distance(offset) < 1e-4)
            {
                continue;
            }
            ground.set_node_pose(prop, key, turn, offset);
            sent.insert(entry, (turn, offset));
        }
    }
}

/// The scene key of the kinematic actor a drawn model node named `node` moves: the first of `actors` whose `.phy` name
/// the node's answers to (`PhysicsObject::FindActorByLooseName` 0x008398F0,
/// [`loose_name_match`](paragon_core::physics::physics_actor::loose_name_match)). Both names are the files' own, the
/// `.mmh`'s node and the `.phy`'s, as the exe compares them: the scene's lower-case key is no name to compare (#580: no
/// node with a capital, "DoorLow" among them, was bound by it, and no leaf moved).
fn bound_actor<'a>(node: &str, actors: &'a [KinematicNode]) -> Option<&'a str> {
    actors
        .iter()
        .find(|a| paragon_core::physics::physics_actor::loose_name_match(node, &a.actor))
        .map(|a| a.key.as_str())
}

/// A model's `.phy` and `.mmh`: the shapes, and the hierarchy whose nodes they hang under (empty where it has none).
pub(crate) fn model_shapes(install: &Index, model: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let phy = install.read(&format!("{model}.phy")).ok()?;
    Some((phy, install.read(&format!("{model}.mmh")).unwrap_or_default()))
}

/// `CCPlaceable::BlocksSight` (0x0067A670) of a placeable of `appearance`: its `placeable_types.BaseType` (the byte
/// +0x638) a door's or 8 ([`paragon_core::game::combat::attack::line_of_sight::placeable_blocks_sight`]).
pub fn blocks_sight(install: &Index, appearance: i32) -> bool {
    paragon_core::game::combat::attack::line_of_sight::placeable_blocks_sight(paragon_data::placeable_types::base_type(
        install, appearance,
    ))
}

/// A placeable's boxes as its actors hold them ([`PropBox`]): each box shape of its `.phy`
/// (`daolib_sys::physics_shapes`), in the frame of the `.mmh` node of its name ([`node_frame`]; none without the
/// model), following that node where its actor is kinematic (`kinematic`, the collision scene's `prop_nodes`: a cobj of
/// `MMHNodeCollisionObjType` 1), as the collision scene's `add_prop` takes the same shapes.
fn prop_boxes(phy: &[u8], mmh: &[u8], kinematic: &[String]) -> Vec<PropBox> {
    let model = if mmh.is_empty() {
        None
    } else {
        paragon_formats::model::read(mmh).ok()
    };
    daolib_sys::physics_shapes(phy)
        .into_iter()
        .filter(|s| s.kind == daolib_sys::ShapeKind::Box)
        .map(|s| {
            let lower = s.node.to_ascii_lowercase();
            PropBox {
                follows: (model.is_some() && kinematic.contains(&lower)).then_some(lower),
                node: model.as_ref().map_or(Affine3A::IDENTITY, |m| node_frame(m, &s.node)),
                local: Affine3A::from_rotation_translation(Quat::from_array(s.rotation), Vec3::from_array(s.position)),
                half_extents: Vec3::from_array(s.dimensions),
                own: s.mask,
            }
        })
        .collect()
}

/// A model node's rest pose in its model: the first node of the name in the file's order, its parents' rotations and
/// translations composed from the top down, unscaled, as the engine poses its actor (DAOLib's `ShapesOf` with the
/// model, dev/COLLISION.md section 2); none for a name the model lacks.
fn node_frame(model: &paragon_formats::model::Hierarchy, name: &str) -> Affine3A {
    let Some(mut at) = model.nodes.iter().position(|n| n.name == name) else {
        return Affine3A::IDENTITY;
    };
    let mut frame = Affine3A::IDENTITY;
    // A node's parent comes before it; the count bounds a file that says otherwise.
    for _ in 0..model.nodes.len() {
        let node = &model.nodes[at];
        frame =
            Affine3A::from_rotation_translation(Quat::from_array(node.rotation), Vec3::from_array(node.translation))
                * frame;
        match node.parent {
            Some(parent) if parent < model.nodes.len() => at = parent,
            _ => break,
        }
    }
    frame
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::ai::pathfinding::placement::WALK_SEGMENT_LIFT;
    use paragon_core::game::traps::TRIGGER_MARGIN;
    use paragon_core::scripting::value::OBJECT_INVALID;
    use paragon_core::world::World;
    use paragon_core::world::placement::{Controller, RAY_LIFT};
    use paragon_core::world::rooms::{LAYOUT_CHUNK, RoomMask};
    use paragon_core::world::state::object::ObjectType;

    /// Every area has one scene (`CCArea::CCArea` 0x00688CB0, `EclipseGame::CreateScene` at 0x006892AE), its level's
    /// static physics in it or not (`IsStaticPhysicsLoaded` 0x0082D7E0, `LoadEnvStatPhys` 0x00822B10 returning at
    /// 0x00822B4E): the walk asks it only where the static physics is, the rays whatever it holds, and an empty one
    /// meets nothing, no pull-in sweep, pick or occlusion ray.
    #[test]
    fn every_area_has_one_scene_the_walk_asks_only_with_static_physics() {
        let with = tree_scene(true);
        assert!(with.walk().is_some_and(|g| Arc::ptr_eq(&g.0, &with.0)));
        let rays = tree_scene(false);
        assert!(rays.walk().is_none());
        assert!(
            rays.camera_sweep([0.0, 0.0, 2.0], [0.0, 3.0, 2.0], 0.25, 0x1024)
                .is_none()
        );
        assert!(rays.cursor_hits([0.0, 0.0, 5.0], [0.0, 0.0, -1.0]).is_empty());
        assert!(rays.sound_ray([0.0, 0.0, 2.0], [0.0, 5.0, 2.0]).is_empty());
    }

    fn scene(sees: &[(i32, &[i32])]) -> Ground {
        scene_of(true, sees)
    }

    /// A scene whose layout lists the rooms of `sees` in its order, each with its visibility list read.
    fn scene_of(chunked: bool, sees: &[(i32, &[i32])]) -> Ground {
        let list: Vec<i32> = sees.iter().map(|(r, _)| *r).collect();
        layout(chunked, &list, sees)
    }

    /// A scene as the area's load leaves it: `list` the layout's room list in order, `read` the visibility list of each
    /// room whose `.rml` was read.
    fn layout(chunked: bool, list: &[i32], read: &[(i32, &[i32])]) -> Ground {
        let sees = read.iter().map(|(r, s)| (*r, s.to_vec())).collect();
        Ground::of(Collision::new(), false, chunked, list, (sees, HashMap::default()), None)
    }

    /// An empty scene whose static physics is loaded or not (the exe's +0x18B, `IsStaticPhysicsLoaded` 0x0082D7E0).
    fn tree_scene(static_physics: bool) -> Ground {
        let mut ground = scene_of(false, &[]);
        Arc::get_mut(&mut ground.0)
            .expect("the scene's only holder")
            .static_physics = static_physics;
        ground
    }

    /// A tree at `at`, unturned and unscaled, of one collision object of `kind` at `position` with `dimensions`.
    fn tree(kind: i32, position: [f32; 3], dimensions: [f32; 3], at: [f32; 3]) -> TreeActor {
        let object = daolib_sys::TreeObject {
            kind,
            position,
            dimensions,
            angles: [0.0; 3],
        };
        TreeActor {
            objects: Arc::new(vec![object]),
            at,
            yaw: 0.0,
            scale: 1.0,
        }
    }

    /// One tree at x = 10 with a sphere of radius 1 for its collision object, which a sight ray along x meets.
    fn one_tree() -> Vec<TreeActor> {
        vec![tree(0, [0.0; 3], [1.0, 0.0, 0.0], [10.0, 0.0, 0.0])]
    }

    /// Adds a placeable of `phy` and `mmh` at `at`, unturned and in the scene, as `owner`; answers its prop.
    fn add(g: &Ground, owner: u32, phy: &[u8], mmh: &[u8], at: [f32; 3], blocks_sight: bool) -> u32 {
        g.add_placeable(owner, phy, mmh, at, [0.0, 0.0, 0.0, 1.0], true, blocks_sight)
            .expect("a prop")
    }

    /// Fixture: a post's half height; a post is 2 cm square and twice this tall.
    const POST_HALF: f32 = 1.0;

    /// Adds a thin post whose foot stands at `at`: a tree's box (the tree mask 0x01001020 shares 0x20 with the walk
    /// line's 0x24; Nonwalkable, never ground).
    fn add_post(g: &Ground, at: [f32; 3]) {
        let post = tree(2, [0.0, 0.0, POST_HALF], [0.01, 0.01, POST_HALF], at);
        assert_eq!(g.add_trees(&[post]), 1);
    }

    const TREE_RAY: ([f32; 3], [f32; 3]) = ([0.0, 0.0, 0.0], [20.0, 0.0, 0.0]);

    /// 0x00531E96: with no scene the function answers false and makes nothing.
    #[test]
    fn attach_to_physics_scene_answers_false_with_no_scene() {
        assert!(!attach_to_physics_scene(None, &one_tree()));
    }

    /// 0x00531EAD to 0x00531EB1: a scene whose static physics is loaded (slot 0x94) takes no tree actor; false is
    /// answered and the scene is as it was.
    #[test]
    fn attach_to_physics_scene_makes_no_actor_where_static_physics_is_loaded() {
        let scene = tree_scene(true);
        assert!(scene.is_static_physics_loaded());
        assert!(!attach_to_physics_scene(Some(&scene), &one_tree()));
        assert!(
            scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK),
            "no tree shape is in the scene"
        );
    }

    /// 0x00531EB3 to 0x00531F09: a scene without static physics gets the tree's actor (`CreatePhysicsActor` 0x005313E0)
    /// and true is answered; the tree's shape is then met by the scene's rays.
    #[test]
    fn attach_to_physics_scene_makes_the_actor_where_no_static_physics_is_loaded() {
        let scene = tree_scene(false);
        assert!(!scene.is_static_physics_loaded());
        assert!(scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK), "an empty scene");
        assert!(attach_to_physics_scene(Some(&scene), &one_tree()));
        assert!(
            !scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK),
            "the tree's sphere stops the ray"
        );
    }

    /// The test at 0x00531EAF is of the scene, not of the tree: the same trees are refused by a scene with static
    /// physics and taken by one without, in either order.
    #[test]
    fn attach_to_physics_scene_goes_by_the_scene_not_the_trees() {
        let trees = one_tree();
        let (with, without) = (tree_scene(true), tree_scene(false));
        assert!(!attach_to_physics_scene(Some(&with), &trees));
        assert!(attach_to_physics_scene(Some(&without), &trees));
        assert!(!attach_to_physics_scene(Some(&with), &trees));
        assert!(with.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK));
        assert!(!without.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK));
    }

    /// `CreatePhysicsActor` (0x005313E0, called at 0x00531F03) makes no actor for a tree with no collision object
    /// (0x00531444), yet the attach itself is done and answers true (0x00531F09).
    #[test]
    fn attach_to_physics_scene_answers_true_for_a_tree_with_no_collision_object() {
        let scene = tree_scene(false);
        let mut trees = one_tree();
        trees[0].objects = Arc::new(Vec::new());
        assert!(attach_to_physics_scene(Some(&scene), &trees));
        assert!(scene.ray_clear(TREE_RAY.0, TREE_RAY.1, SIGHT_MASK), "nothing to meet");
    }

    /// An area and, in it, creature a at the origin and creature b `apart` along x.
    fn two_apart(apart: f32) -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO.core());
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO.core());
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(apart, 0.0, 0.0).core());
        (w, a, b)
    }

    fn two() -> (World, u32, u32) {
        two_apart(5.0)
    }

    /// Fixture: the ray's height before the lift.
    const RAY_HEIGHT: f32 = 1.2;
    /// Fixture: how far the ray runs.
    const REACHED: f32 = 20.0;
    /// Fixture: where the test's box stands.
    const BOX_AT: f32 = 10.0;
    /// Fixture: how far beside the box a clear ray runs.
    const ASIDE: f32 = 30.0;
    /// Fixture: the prop's object id.
    const PROP: u32 = 7;

    /// `CCArea::IsSegmentClearExceptMover` 0x0067CFA0 with the creatures-excluded flag: a placeable's shape (group 0x4
    /// is in mask 0x2011124) blocks the ray, with both ends lifted by 0.500001 (0x0067D030), and nothing blocks an
    /// empty scene.
    #[test]
    fn is_segment_clear_except_mover_with_creatures_excluded_stops_at_a_shape() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let g = scene(&[]);
        let (eye, beyond) = ([0.0, 0.0, RAY_HEIGHT], [REACHED, 0.0, RAY_HEIGHT]);
        assert!(g.segment_clear_except_creatures(eye, beyond));
        let (phy, mmh) = model_shapes(&install, "plc_invisowide_01_0").expect("the exit's shapes");
        add(&g, PROP, &phy, &mmh, [BOX_AT, 0.0, 0.0], true);
        assert!(!g.segment_clear_except_creatures(eye, beyond));
        // Beside the box: clear.
        assert!(g.segment_clear_except_creatures([0.0, ASIDE, RAY_HEIGHT], [REACHED, ASIDE, RAY_HEIGHT]));
    }

    /// Fixture: how far to either side of the box a lift test's segment runs along x.
    const ACROSS: f32 = 5.0;

    /// 0x0067D022..0x0067D034: both ends are raised by 0.500001 (0xB0DAA0) before the cast. A segment that passes under
    /// the box only as given meets it once raised; one that crosses the box's top only as given clears it once raised.
    #[test]
    fn is_segment_clear_except_mover_lifts_both_ends() {
        let g = boxes_at(&[(OWNER, [0.0; 3])]);
        let along = |z: f32| ([-ACROSS, 0.0, z], [ACROSS, 0.0, z]);
        let (from, to) = along(-HALF_EXTENT - RAY_LIFT / 2.0);
        assert!(g.ray_clear(from, to, SAFE_FLAG_MASK), "under the box as given");
        assert!(
            !g.segment_clear_except_creatures(from, to),
            "through the box once raised"
        );
        let (from, to) = along(HALF_EXTENT - RAY_LIFT / 2.0);
        assert!(!g.ray_clear(from, to, SAFE_FLAG_MASK), "through the box as given");
        assert!(g.segment_clear_except_creatures(from, to), "over the box once raised");
        // Only z is raised: a segment beside the box in y stays beside it.
        assert!(g.segment_clear_except_creatures([-ACROSS, 2.0 * HALF_EXTENT, 0.0], [ACROSS, 2.0 * HALF_EXTENT, 0.0]));
    }

    /// Fixture: the creature controllers' group, the hit flag 0x10 that 0x0067D0C4 tests.
    const CREATURE_GROUP: u32 = 0x10;

    /// 0x0067CFF0 and 0x0067D03A: the creatures-excluded flag casts under 0x2011124, the flag clear under 0x2011134.
    /// The two differ by the creature controllers' group alone, so with the flag set no controller can be the hit, and
    /// a placeable's shape (group 0x4) is met under either mask.
    #[test]
    fn is_segment_clear_except_mover_masks_differ_by_the_creature_group() {
        assert_eq!(SAFE_FLAG_MASK, 0x0201_1124);
        assert_eq!(WALK_MASK, 0x0201_1134);
        assert_eq!(WALK_MASK & !CREATURE_GROUP, SAFE_FLAG_MASK);
        assert_eq!(SAFE_FLAG_MASK & CREATURE_GROUP, 0);
        assert_ne!(SAFE_FLAG_MASK & PLACEABLES_GROUP, 0);
        // Under the flag clear, the level's and the placeables' shapes are met as well (the ray IsLocationSafe casts).
        let g = boxes_at(&[(OWNER, [0.0; 3])]);
        assert!(
            g.segment_hit_distance([-ACROSS, 0.0, 0.0], [ACROSS, 0.0, 0.0])
                .is_some()
        );
        let z = -RAY_LIFT;
        assert!(!g.segment_clear_except_creatures([-ACROSS, 0.0, z], [ACROSS, 0.0, z]));
        // An empty scene: nothing is hit, the answer is true (0x0067D0AD).
        let empty = scene(&[]);
        assert!(empty.segment_clear_except_creatures([-ACROSS, 0.0, 0.0], [ACROSS, 0.0, 0.0]));
        assert!(
            empty
                .segment_hit_distance([-ACROSS, 0.0, 0.0], [ACROSS, 0.0, 0.0])
                .is_none()
        );
    }

    /// #242: Ostagar's tower gates use a door's state controller but are not doors (BaseType 5); a door (appearance 94,
    /// `bhm700ip_sidedoor`'s, COLLISION.md section 2) is one.
    #[test]
    fn the_tower_gates_are_not_doors() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let is_door = |appearance| {
            paragon_data::placeable_types::base_type(&install, appearance)
                == Some(paragon_core::world::objects::door::DOOR_BASE_TYPE)
        };
        assert!(!is_door(220), "the closed gate");
        assert!(!is_door(219), "the open gate");
        assert!(is_door(94), "a side door");
    }

    /// #256: an invisible area exit (`PLC_invisowide_01_0`: no mesh, a `.phy` box with Placeables and Nonwalkable,
    /// 0x81000004) is met by the cursor's ray and gives its owner; as a door whose state does not block (mask 1, Items)
    /// it is still met by the cursor and no longer by sight's or the walkers' masks; inactive, by nothing.
    #[test]
    fn the_cursor_meets_a_shape_with_nothing_drawn() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (phy, mmh) = model_shapes(&install, "plc_invisowide_01_0").expect("the exit's shapes");
        let g = scene(&[]);
        let prop = add(&g, 7, &phy, &mmh, [10.0, 0.0, 0.0], true);
        // From 10 m off, level with the box's middle (1.7 m up), toward it.
        let (eye, along) = ([0.0, 0.0, 1.7], [1.0, 0.0, 0.0]);
        let first = |g: &Ground| g.cursor_hits(eye, along).first().map(|(h, o)| (h.bits0, *o));
        let sweep = || {
            g.0.collision
                .read()
                .unwrap()
                .sweep_first(eye, 0.1, 0.25, [20.0, 0.0, 0.0], SIGHT_MASK, &[])
        };
        let sdk_end = || {
            g.0.collision
                .write()
                .unwrap()
                .move_controller(
                    daolib_sys::ControllerMove {
                        centre: eye,
                        radius: 0.25,
                        height: 0.1,
                        motion: [20.0, 0.0, 0.0],
                        step_offset: 0.0,
                        contact_offset: 0.1,
                        slope_limit: controller::SLOPE_LIMIT,
                        min_distance: controller::MIN_DIST,
                        elapsed: 1.0 / 30.0,
                        mask: SIGHT_MASK,
                    },
                    &[],
                )
                .expect("SDK controller")
                .centre[0]
        };
        assert_eq!(first(&g), Some((0x8100_0004, Some(7))));
        assert!(sweep().is_some(), "the closed leaf blocks PhysX sweeps");
        assert!(sdk_end() < 10.0, "closed leaf blocks the SDK controller");
        let set = |shapes| g.apply_shapes(prop, shapes, Some(&(phy.clone(), mmh.clone())));
        set(Shapes::Door { blocks: false });
        assert!(sweep().is_none(), "the open door's mask filters PhysX candidates");
        assert!(sdk_end() > 19.9, "opening invalidates the SDK controller scene");
        assert_eq!(first(&g), Some((1, Some(7))));
        assert!(g.ray_clear(eye, [20.0, 0.0, 1.7], SIGHT_MASK));
        assert!(g.segment_hit_distance(eye, [20.0, 0.0, 1.7]).is_none());
        set(Shapes::Door { blocks: true });
        assert!(
            sweep().is_some(),
            "restoring the mask restores collision without rebuilding the SDK index"
        );
        assert_eq!(first(&g), Some((0x8100_0004, Some(7))));
        assert!(!g.ray_clear(eye, [20.0, 0.0, 1.7], SIGHT_MASK));
        assert!(sdk_end() < 10.0, "closing restores SDK controller collision");
        set(Shapes::Off);
        assert!(sweep().is_none(), "inactive props are absent from every query");
        assert!(sdk_end() > 19.9, "disabled props are absent from the SDK scene");
        assert_eq!(first(&g), None);
    }

    /// `CCArea::IsSegmentClear` (0x0067C530) and `LineOfSight` (0x0067C3F0) in a level with no static physics: the
    /// area's scene (`CreateScene` 0x0040AE60 at 0x006892AE) holds the placeables' shapes alone (`LoadEnvStatPhys`
    /// 0x00822B10 returns at 0x00822B4E, 0x00822B79), so the 0x24 ray is blocked by a placeable there and by nothing
    /// else.
    #[test]
    fn a_level_with_no_static_physics_is_seen_through_but_for_its_placeables() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let sight = Ground::scene(&install, "brc201d");
        assert!(sight.walk().is_none(), "brc201d has no static physics");
        let (eye, beyond) = ([0.0, 0.0, 1.7], [20.0, 0.0, 1.7]);
        assert!(
            sight.line_of_sight(eye, beyond) && sight.ray_clear(eye, beyond, SIGHT_MASK),
            "nothing in the way"
        );
        let (phy, mmh) = model_shapes(&install, "plc_invisowide_01_0").expect("the exit's shapes");
        add(&sight, 7, &phy, &mmh, [10.0, 0.0, 0.0], true);
        assert!(
            !sight.ray_clear(eye, beyond, SIGHT_MASK),
            "the eye-to-eye ray stops at the placeable"
        );
        assert!(!sight.line_of_sight(eye, beyond), "and so does the line of sight");
    }

    /// #281: a door's leaf shape is in the frame of its leaf node (`DoorLow`, moved by its own translation in the
    /// `.mmh`): the Dust Town house door (`PLC_DoorLgDwf_03_0`, the shape at 1 in a node at -1) spans its place, as the
    /// running game's cursor meets it, not one side of it as the `.phy` alone puts it.
    #[test]
    fn a_door_leaf_is_taken_in_its_nodes_frame() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (phy, mmh) = model_shapes(&install, "plc_doorlgdwf_03_0").expect("the door's shapes");
        let meets = |mmh: &[u8], x: f32| {
            let g = scene(&[]);
            add(&g, 7, &phy, mmh, [0.0, 0.0, 0.0], true);
            g.cursor_hits([x, -3.0, 1.5], [0.0, 1.0, 0.0]).first().map(|(_, o)| *o) == Some(Some(7))
        };
        // With the hierarchy: across the place, both sides of it.
        assert!(meets(&mmh, -0.7) && meets(&mmh, 0.0) && meets(&mmh, 0.7));
        // The file's own position alone puts the leaf on the +x side only.
        assert!(!meets(&[], -0.7) && meets(&[], 0.7));
    }

    /// `PhysicsObject::FindActorByLooseName` (0x008398F0) binds a model node to the kinematic actor of the same name as
    /// the files give both, letter case and all: the drawn "DoorLow" moves the actor the `.phy` names "DoorLow", sent
    /// to the scene under its key; a name the files do not share binds nothing. #580: matched against the scene's
    /// lower-case key, no node with a capital was bound and no door's leaf followed its node.
    #[test]
    fn a_drawn_node_binds_the_kinematic_actor_of_its_files_name() {
        let actors = [KinematicNode {
            actor: "DoorLow".to_owned(),
            key: "doorlow".to_owned(),
        }];
        assert_eq!(bound_actor("DoorLow", &actors), Some("doorlow"));
        assert_eq!(
            bound_actor("doorlow", &actors),
            None,
            "the names are compared as they are"
        );
        assert_eq!(bound_actor("DoorHigh", &actors), None);
        let numbered = [KinematicNode {
            actor: "Leaf2.0".to_owned(),
            key: "leaf2.0".to_owned(),
        }];
        assert_eq!(
            bound_actor("Leaf1.0", &numbered),
            Some("leaf2.0"),
            "0x008399BA's loose digit"
        );
    }

    /// The tag of the estate's kitchen door (#580), `genip_door_fer_lrg` (appearance 7, `PLC_LrgFerDrB_01_0`), and the
    /// estate it stands in (layout den401d).
    const KITCHEN_DOOR: &str = "genip_door_fer_lrg2";
    const ESTATE: &str = "den211ar_arl_eamon_estate_1";

    /// The kitchen door's one shape, `CollisionBox01`, hangs under its leaf node `DoorLow` in a kinematic cobj
    /// (`MMHNodeCollisionObjType` 1): the scene keeps the node by the `.phy`'s name, which the drawn model's node
    /// binds to, and by its lower-case key.
    #[test]
    fn the_kitchen_doors_leaf_is_kept_by_its_files_node_name() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (phy, mmh) = model_shapes(&install, "plc_lrgferdrb_01_0").expect("the door's shapes");
        let g = scene(&[]);
        let prop = add(&g, 7, &phy, &mmh, [0.0; 3], true);
        let leaf = KinematicNode {
            actor: "DoorLow".to_owned(),
            key: "doorlow".to_owned(),
        };
        assert_eq!(g.kinematic_nodes(prop), [leaf]);
        assert_eq!(bound_actor("DoorLow", &g.kinematic_nodes(prop)), Some("doorlow"));
    }

    /// StateCnt_Door's rows: 0 Closed_Unlocked (BlockVis 1), 2 Open (BlockVis 0).
    const DOOR_SHUT: i32 = 0;
    const DOOR_OPEN: i32 = 2;
    /// The kitchen walk: from the hall along the stuck hero's line (#580, y -7.941) to well inside the kitchen, and how
    /// near its end the walker is to have arrived.
    const LINE_Y: f32 = -7.941;
    const FROM_X: f32 = 3.1;
    const TO_X: f32 = 0.5;
    const ARRIVED: f32 = 0.1;
    /// The kitchen door's leaf plane, the door's x.
    const LEAF_X: f32 = 2.006;
    /// A run's frame, a thirtieth of a second, the step it takes at 6 m/s, and frames enough for the walk twice.
    const RUN_FRAME: f32 = 1.0 / 30.0;
    const RUN_STEP: f32 = 0.2;
    const RUN_FRAMES: usize = 60;
    /// The hero's controller: 1.8 m tall, the party's 0.35 m radius.
    const HERO_HEIGHT: f32 = 1.8;
    const HERO_RADIUS: f32 = 0.35;

    /// The estate and its kitchen door as the area places it, with the door's appearance.
    fn kitchen_door(install: &Index) -> (crate::world::area::Area, crate::world::area::Placed, i32) {
        let area = crate::world::area::Area::read(install, ESTATE).expect("the estate");
        let door = area
            .placeables
            .iter()
            .find(|p| p.tag == KITCHEN_DOOR)
            .expect("the kitchen door")
            .clone();
        let appearance = crate::world::area::placeable_appearance(install, &door.template).expect("its appearance");
        (area, door, appearance)
    }

    /// The kitchen door made in `w`, in `area`, active, at its place and facing, with no BaseType byte given; and its
    /// facing.
    fn add_kitchen_door(w: &mut World, door: &crate::world::area::Placed, appearance: i32, area: u32) -> (u32, f32) {
        let id = w.add(ObjectType::Placeable, &door.tag, &door.template, area, door.at.core());
        w.model_state_mut(id).unwrap().appearance = appearance;
        w.activity_mut(id).unwrap().active = true;
        let facing = door.turn.to_euler(EulerRot::XYZ).2.to_degrees();
        w.place_mut(id).unwrap().set_facing(facing);
        assert_eq!(w.placeable(id).unwrap().base_type, None, "no byte given");
        (id, facing)
    }

    /// The hero's capsule run along the kitchen line from the hall over `ground`: the x it ends at.
    fn kitchen_walk(ground: &Ground, floor_above: f32) -> f32 {
        let floor = ground.height([FROM_X, LINE_Y, floor_above]);
        let mut feet = [FROM_X, LINE_Y, floor];
        let mut slide = controller::Slide(0.0);
        for _ in 0..RUN_FRAMES {
            let here = Vec2::new(feet[0], feet[1]);
            let step = here + (Vec2::new(TO_X, LINE_Y) - here).clamp_length_max(RUN_STEP);
            let capsule = Controller::new(HERO_HEIGHT, HERO_RADIUS);
            feet = ground
                .controller_step(feet, step.to_array(), capsule, &[], &mut slide, RUN_FRAME)
                .feet
                .to_array();
        }
        feet[0]
    }

    /// #580: the estate's kitchen door, a door to the tables (placeable_types' BaseType 1) whose byte the world was not
    /// given, holds a capsule walked at its doorway shut (state 0, Closed_Unlocked: `SetCollisionBlocking` 0x0074D350
    /// writes the object's own mask) and lets it through opened (state 2, Open: mask 1, Items, out of the walkers'
    /// 0x02011134), its leaf where its node rests either way. The walk is the stuck one's: along y -7.941 from the hall
    /// toward the kitchen, the leaf's plane at x 2.006, where the hero was held at x 2.470 (its radius 0.35 and the
    /// contact offset 0.1 off the leaf's face).
    #[test]
    fn the_kitchen_door_opened_lets_the_walker_through_its_doorway() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (area, door, appearance) = kitchen_door(&install);
        let mut w = World::default();
        let (id, facing) = add_kitchen_door(&mut w, &door, appearance, OBJECT_INVALID);
        let model = model_shapes(&install, "plc_lrgferdrb_01_0").expect("the door's shapes");
        let mut walk = |state: i32| {
            w.placeable_mut(id).unwrap().load(state);
            let data = InstallData::new(&install, None);
            let shapes = shapes_now(&w, &data, &install, id, appearance).expect("its shapes");
            let ground = Ground::read(&install, &area.layout);
            let turn = Quat::from_rotation_z(facing.to_radians()).to_array();
            let prop = ground
                .add_placeable(
                    id,
                    &model.0,
                    &model.1,
                    door.at.to_array(),
                    turn,
                    shapes.in_scene(),
                    true,
                )
                .expect("the door's prop");
            ground.apply_shapes(prop, shapes, Some(&model));
            (shapes, kitchen_walk(&ground, door.at.z + 1.0))
        };
        let (shapes, x) = walk(DOOR_SHUT);
        assert_eq!(shapes, Shapes::Door { blocks: true });
        assert!(x > LEAF_X, "the shut leaf holds the walker in the hall: x {x}");
        let (shapes, x) = walk(DOOR_OPEN);
        assert_eq!(shapes, Shapes::Door { blocks: false });
        assert!(
            x < TO_X + ARRIVED,
            "the opened door lets the walker into the kitchen: x {x}"
        );
    }

    /// #580, the running game's state: [`placeable_shapes`] puts each placeable in the area's scene once, and a scene
    /// that is the same one again keeps its props. The root motion's step took the scene through a scope over the
    /// resource, which put it back as a resource added again, and the system, taking that for a new scene, put every
    /// placeable in again as a prop of its own, the old ones staying: the kitchen door, shut then, kept a shut copy
    /// across its doorway after it opened, and the walker was held there. Here the scene is scoped so between the shut
    /// door's frame and the opened one's: one prop of the door, and the walker goes through.
    #[test]
    fn a_scene_scoped_again_keeps_one_prop_a_placeable_and_the_opened_door_lets_the_walker_through() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (area, door, appearance) = kitchen_door(&install);
        let mut w = World::default();
        let hero_area = w.place(w.hero()).map_or(OBJECT_INVALID, |h| h.area);
        let (id, _) = add_kitchen_door(&mut w, &door, appearance, hero_area);
        w.placeable_mut(id).unwrap().load(DOOR_SHUT);
        let mut app = App::new();
        app.insert_resource(crate::world::level::Install(install.clone()))
            .insert_resource(Ground::read(&install, &area.layout));
        crate::scripting::rules::rules_into(app.world_mut(), w);
        app.world_mut()
            .run_system_cached(placeable_shapes)
            .expect("the shut door's frame");
        // As root_motion's step took the scene: out of the world and back, a resource added again.
        app.world_mut().resource_scope(|_, _: Mut<Ground>| {});
        crate::scripting::rules::rules_mut(app.world_mut())
            .placeable_mut(id)
            .unwrap()
            .load(DOOR_OPEN);
        app.world_mut()
            .run_system_cached(placeable_shapes)
            .expect("the opened door's frame");
        let ground = app.world().resource::<Ground>().clone();
        let props = ground
            .0
            .props
            .lock()
            .unwrap()
            .values()
            .filter(|p| p.owner == id)
            .count();
        assert_eq!(props, 1, "the door is one prop of the scene");
        let x = kitchen_walk(&ground, door.at.z + 1.0);
        assert!(
            x < TO_X + ARRIVED,
            "the opened door lets the walker into the kitchen: x {x}"
        );
    }

    /// A .phy capsule is posed as the engine hands it to PhysX: the file's pose with the capsule's own frame inside it
    /// (a turn of -pi/2 about x, radius + height / 2 up the file's z: 0x005AF440, 0x005AF750, 0x005AF7E0, 0x0081B420;
    /// native/daolib_shim.cpp's `ShapeLocalPose`). The Fade's pedestal (`plc_fade_pedestal_0`: one capsule, r 0.468,
    /// h 0.722, at z -0.235, the model 0 to 1.19 m tall and 0.33 m about its axis) stands upright to the model's top,
    /// where the capsule along the file's own y lay on its side at z -0.70 to 0.23, reaching 0.83 m to either side.
    #[test]
    fn a_capsule_stands_along_the_files_z() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let (phy, mmh) = model_shapes(&install, "plc_fade_pedestal_0").expect("the pedestal's shapes");
        let shapes = daolib_sys::physics_shapes(&phy);
        let [capsule] = shapes.as_slice() else {
            panic!("one shape")
        };
        assert_eq!(capsule.kind, daolib_sys::ShapeKind::Capsule);
        // The centre: radius + height / 2 above the file's -0.235, the middle of the model's 0 to 1.19.
        assert!((capsule.position[2] - 0.5935).abs() < 1e-3, "{:?}", capsule.position);
        let g = scene(&[]);
        add(&g, 7, &phy, &mmh, [0.0, 0.0, 0.0], true);
        let meets =
            |eye: [f32; 3], along: [f32; 3]| g.cursor_hits(eye, along).first().map(|(_, o)| *o) == Some(Some(7));
        // Level with the model's top (1.15 m) and its middle, across its axis: met.
        assert!(meets([0.0, -3.0, 1.15], [0.0, 1.0, 0.0]));
        assert!(meets([-3.0, 0.0, 0.6], [1.0, 0.0, 0.0]));
        // 0.7 m off the axis, beyond the radius, where the capsule on its side reached: not met.
        assert!(!meets([-3.0, 0.7, -0.1], [1.0, 0.0, 0.0]));
        assert!(!meets([0.7, -3.0, 0.6], [0.0, 1.0, 0.0]));
    }

    #[test]
    fn no_room_list_passes_everyone() {
        let (w, a, b) = two();
        assert!(scene(&[]).views(&w, a, b));
    }

    /// Puts each creature in a room, as [`Ground::room_of`] would have cast it at its place.
    fn put(g: &Ground, w: &World, rooms: &[(u32, i32)]) {
        let mut kept = g.0.rooms.lock().unwrap();
        for &(id, room) in rooms {
            kept.insert(id, (w.place(id).unwrap().position, room));
        }
    }

    /// #240: in a chunked area every chunk's masks are all ones (0x005C8EFE), so a creature in one chunk views a
    /// creature in any other, though a chunk's `.rml` lists no room it sees; one in no room (out of every area) is not
    /// viewed.
    #[test]
    fn a_chunk_views_every_chunk() {
        let (mut w, a, b) = two();
        let g = scene_of(true, &[(65546, &[]), (65547, &[])]);
        put(&g, &w, &[(a, 65546), (b, 65547)]);
        assert!(g.views(&w, a, b));
        assert!(g.views(&w, b, a));
        w.put_in_area(b, OBJECT_INVALID);
        assert!(!g.views(&w, a, b), "a candidate in no room");
        assert!(!g.views(&w, b, a), "a perceiver in no room");
    }

    /// `CRoom::SeesRoom` 0x00A285D0 answers false for no other room before any mask is read (0x00A285D6, 0x00A285EC): a
    /// creature in no room is viewed by no one, not even from the layout chunk, whose seen half is every bit.
    #[test]
    fn sees_room_answers_false_for_no_other_room() {
        let (mut w, a, b) = two();
        let area = w.place(b).unwrap().area;
        let g = scene_of(false, &[(1101, &[1103]), (1103, &[])]);
        put(&g, &w, &[(a, LAYOUT_CHUNK), (b, 1103)]);
        w.put_in_area(b, OBJECT_INVALID);
        assert!(!g.views(&w, a, b));
        put(&g, &w, &[(a, 1101)]);
        assert!(!g.views(&w, a, b));
        w.put_in_area(b, area);
        assert!(g.views(&w, a, b), "the same pair with the other in a listed room");
    }

    /// Indoors the masks are the layout's: a room views its own and those its `.rml` lists (0x005C87F0).
    #[test]
    fn a_room_views_its_own_and_those_it_lists() {
        let (w, a, b) = two();
        let g = scene_of(false, &[(1101, &[1103]), (1103, &[]), (1325, &[])]);
        put(&g, &w, &[(a, 1101), (b, 1325)]);
        assert!(!g.views(&w, a, b));
        put(&g, &w, &[(b, 1103)]);
        assert!(g.views(&w, a, b));
        assert!(!g.views(&w, b, a), "1103 lists no room");
        put(&g, &w, &[(b, 1101)]);
        assert!(g.views(&w, b, a));
    }

    /// `BuildRoomMasks` (0x005C87F0) builds every room of the layout (0x00A28FC0 for each): each room's own mask is its
    /// own bit, the bit of its index (`RoomMask::SetOwn`), and no other.
    #[test]
    fn build_room_masks_gives_every_room_its_own_bit() {
        let g = scene_of(false, &[(1101, &[]), (1103, &[]), (1325, &[])]);
        assert_eq!(g.own_of(1101), RoomMask::from_index(0));
        assert_eq!(g.own_of(1103), RoomMask::from_index(1));
        assert_eq!(g.own_of(1325), RoomMask::from_index(2));
        assert_eq!(
            g.seen_from(1325),
            RoomMask::from_index(2),
            "a room listing none sees only itself"
        );
    }

    /// A room's visible mask is its own bit with the bit of each listed room the layout holds (0x00A29050); a listed
    /// room the layout lacks adds nothing.
    #[test]
    fn build_room_masks_adds_the_listed_rooms_the_layout_holds() {
        let g = scene_of(false, &[(1101, &[1325, 1200]), (1103, &[]), (1325, &[])]);
        let expected = RoomMask(RoomMask::from_index(0).0 | RoomMask::from_index(2).0);
        assert_eq!(g.seen_from(1101), expected);
        assert!(!g.seen_from(1101).intersects(g.own_of(1103)), "1103 is not listed");
    }

    /// A slot with no room is skipped (0x005C881B): a room the layout does not hold has no masks, so it sees no room
    /// and no room sees it.
    #[test]
    fn build_room_masks_skips_a_room_the_layout_lacks() {
        let g = scene_of(false, &[(1101, &[1200]), (1103, &[])]);
        assert_eq!(g.own_of(1200), RoomMask::default());
        assert_eq!(g.seen_from(1200), RoomMask::default());
        assert!(!g.seen_from(1101).intersects(g.own_of(1200)));
        assert!(!g.seen_from(1200).intersects(g.own_of(1103)));
    }

    /// An empty room array builds no masks (0x005C87FF); with no rooms to test, the area query lets every pair through
    /// (0x00685B50, as [`Ground::views`] does where the level lists no rooms).
    #[test]
    fn build_room_masks_builds_nothing_for_no_rooms() {
        let (w, a, b) = two();
        let g = scene_of(false, &[]);
        assert!(g.views(&w, a, b));
        assert!(g.views(&w, b, a));
    }

    /// An indoor scene as `LoadInteriorRooms` 0x005C8F90 leaves it: `rooms` the layout's list in order, `read` the
    /// visibility list of each room whose `.rml` was read.
    fn interior(rooms: &[i32], read: &[(i32, &[i32])]) -> Ground {
        layout(false, rooms, read)
    }

    /// A layout of no rooms makes none and builds no masks (0x005C9018): no room has a bit, and the area query lets
    /// every pair through.
    #[test]
    fn load_interior_rooms_makes_nothing_for_a_layout_of_no_rooms() {
        let (w, a, b) = two();
        let g = interior(&[], &[]);
        assert!(g.views(&w, a, b));
        assert_eq!(g.rooms_seen(&w, a), RoomMask::ALL);
    }

    /// Room `key` is made with the number the list holds at place `key` (0x005C9045-0x005C9053): a room's bit is its
    /// place in the list, whatever its number.
    #[test]
    fn load_interior_rooms_gives_each_room_its_place_in_the_list() {
        let g = interior(&[1325, 1101, 1103], &[(1325, &[]), (1101, &[]), (1103, &[])]);
        assert_eq!(g.own_of(1325), RoomMask::from_index(0));
        assert_eq!(g.own_of(1101), RoomMask::from_index(1));
        assert_eq!(g.own_of(1103), RoomMask::from_index(2));
    }

    /// A room whose `.rml` is missing keeps its place (after `LoadRml` the caller tests the room's load state alone
    /// and stores the room, 0x005C90CE-0x005C90F3): it has
    /// its own bit and sees itself alone, a room listing it sees it, and the rooms after it keep their places.
    #[test]
    fn load_interior_rooms_keeps_a_room_whose_file_is_not_read() {
        let (w, a, b) = two();
        let g = interior(&[1101, 1200, 1103], &[(1101, &[1200]), (1103, &[])]);
        assert_eq!(g.own_of(1200), RoomMask::from_index(1));
        assert_eq!(g.seen_from(1200), RoomMask::from_index(1));
        assert_eq!(
            g.own_of(1103),
            RoomMask::from_index(2),
            "the next room's place is unchanged"
        );
        put(&g, &w, &[(a, 1101), (b, 1200)]);
        assert!(g.views(&w, a, b), "1101 lists it");
        assert!(!g.views(&w, b, a), "it lists no room");
        put(&g, &w, &[(a, 1200)]);
        assert!(g.views(&w, a, b), "two in the room view each other");
    }

    /// The masks are built after every room is made (0x005C9127): a room sees a room it lists that comes later in the
    /// list as it does one that comes earlier.
    #[test]
    fn load_interior_rooms_builds_the_masks_after_every_room() {
        let g = interior(&[1101, 1103, 1325], &[(1101, &[1325]), (1103, &[]), (1325, &[1101])]);
        let both = RoomMask(RoomMask::from_index(0).0 | RoomMask::from_index(2).0);
        assert_eq!(g.seen_from(1101), both, "the first lists the last");
        assert_eq!(g.seen_from(1325), both, "the last lists the first");
    }

    /// `Stub::ReturnTrue_4` 0x00722AE0 (`mov al, 1`) is a terrain chunk's slot 0x54, the room walk's test of its origin
    /// (0x00687EE8-0x00687EEE): a creature in one chunk walks to a creature in any other, though the two chunks list no
    /// room they see or connect to and every door between them blocks. The same two rooms indoors are refused.
    #[test]
    fn return_true_4_lets_the_room_walk_pass_from_any_chunk() {
        let (w, a, b) = two();
        let blocked = |_: i32, _: i32| true;
        let chunks = scene_of(true, &[(65546, &[]), (65547, &[])]);
        put(&chunks, &w, &[(a, 65546), (b, 65547)]);
        assert!(chunks.walks(&w, a, b, &blocked));
        assert!(chunks.walks(&w, b, a, &blocked));
        let rooms = scene_of(false, &[(65546, &[]), (65547, &[])]);
        put(&rooms, &w, &[(a, 65546), (b, 65547)]);
        assert!(!rooms.walks(&w, a, b, &blocked), "indoors the walk finds no way");
    }

    #[test]
    fn creatures_over_no_room_share_the_layout_chunk() {
        // An empty scene puts no creature over a room's geometry: `IAreaLayout::RoomAt` (0x005D1E00) answers the layout
        // chunk for both (`GetLayoutChunk` 0x005CA100), so each is in the other's room (the same chunk) and has one at
        // all.
        let (w, a, b) = two();
        let ground = scene(&[(1101, &[1102])]);
        assert_eq!(ground.room_of(&w, a), Some(LAYOUT_CHUNK));
        assert!(ground.views(&w, a, b));
    }

    /// `CRoom::SeesRoom` 0x00A285D0 tests the seen room's own bit (+0x278) against the viewer room's seen half
    /// (+0x288): a room on the viewer's list that the layout gives no index has no bit, so it is not viewed though
    /// listed.
    #[test]
    fn a_listed_room_is_viewed_by_its_own_bit() {
        let (w, a, b) = two();
        let g = scene_of(false, &[(1101, &[1103, 1200]), (1103, &[])]);
        put(&g, &w, &[(a, 1101), (b, 1103)]);
        assert!(g.views(&w, a, b));
        assert!(g.seen_from(1101).intersects(g.own_of(1103)));
        put(&g, &w, &[(b, 1200)]);
        assert!(!g.views(&w, a, b), "1200 is listed but holds no index");
    }

    /// The layout chunk's masks are every bit on both halves (0x00A29097): from it every indexed room is viewed, and a
    /// creature in it is viewed from every room, listed or not.
    #[test]
    fn the_layout_chunk_views_and_is_viewed_by_every_room() {
        let (w, a, b) = two();
        let g = scene_of(false, &[(1101, &[]), (1103, &[])]);
        let chunk = LAYOUT_CHUNK;
        put(&g, &w, &[(a, chunk), (b, 1103)]);
        assert!(g.views(&w, a, b));
        assert!(g.views(&w, b, a));
        assert_eq!(g.own_of(chunk), RoomMask::ALL);
    }

    /// A room the layout gives no index has no own bit (`RoomMask::SetOwn` 0x0067B890 of -1): no room views a creature
    /// in it, not even a creature in the same room.
    #[test]
    fn a_room_with_no_index_is_viewed_by_no_one() {
        let (w, a, b) = two();
        let g = scene_of(false, &[(1101, &[1400])]);
        put(&g, &w, &[(a, 1400), (b, 1400)]);
        assert_eq!(g.own_of(1400), RoomMask::default());
        assert!(!g.views(&w, a, b));
        put(&g, &w, &[(a, 1101)]);
        assert!(!g.views(&w, a, b), "1101 lists 1400, which has no bit");
    }

    /// `IRoomLayout::BuildVisibilityMasks` 0x00A28FC0 with no layout (0x00A28FC3 to 0x00A29097) writes -1 over both
    /// halves: a terrain chunk, the layout chunk and a level with no room list see every room and are seen by every
    /// one.
    #[test]
    fn build_visibility_masks_with_no_layout_sets_every_bit_on_both_halves() {
        let chunks = scene_of(true, &[(65546, &[]), (65547, &[])]);
        assert_eq!(chunks.own_of(65546), RoomMask::ALL);
        assert_eq!(chunks.seen_from(65546), RoomMask::ALL);
        let rooms = scene_of(false, &[(1101, &[]), (1103, &[])]);
        let chunk = LAYOUT_CHUNK;
        assert_eq!(rooms.own_of(chunk), RoomMask::ALL);
        assert_eq!(rooms.seen_from(chunk), RoomMask::ALL);
        let none = scene_of(false, &[]);
        assert_eq!(
            none.room_at([0.0; 3]),
            chunk,
            "a level whose list has no rooms: the layout chunk"
        );
        assert_eq!(
            none.own_of(1101),
            RoomMask::default(),
            "a room the layout does not hold"
        );
    }

    /// 0x00A2902B-0x00A29030: the own half (+0x278) is `RoomMask::SetOwn` of the room's index, its one bit; a room the
    /// layout gives no index (SetOwn of -1) has none.
    #[test]
    fn build_visibility_masks_own_half_is_the_rooms_bit_alone() {
        let g = interior(&[1325, 1101], &[(1325, &[1101]), (1101, &[1325])]);
        assert_eq!(
            g.own_of(1325),
            RoomMask::from_index(0),
            "a listed room adds nothing to the own half"
        );
        assert_eq!(g.own_of(1101), RoomMask::from_index(1));
        assert_eq!(g.own_of(1400), RoomMask::default());
    }

    /// SetOwn writes the own bit into the seen half (+0x288) too, before the list is walked: a room with an empty list,
    /// or none at all (the loop is skipped for a count of 0, 0x00A29037), sees itself alone.
    #[test]
    fn build_visibility_masks_seen_half_starts_as_the_own_bit() {
        let g = interior(&[1101, 1200], &[(1101, &[])]);
        assert_eq!(g.seen_from(1101), RoomMask::from_index(0), "an empty list");
        assert_eq!(g.seen_from(1200), RoomMask::from_index(1), "no list");
        assert_eq!(g.seen_from(1400), RoomMask::default(), "no index, nothing listed");
    }

    /// Each listed id is looked up in the layout (slot +0x10, 0x00A2904E) and its `RoomMask::FromIndex` bit ORed into
    /// the seen half (0x00A2906E-0x00A29083); an id the layout does not hold (null, 0x00A29052) is skipped and the walk
    /// goes on to the entries after it.
    #[test]
    fn build_visibility_masks_ors_the_bit_of_each_listed_room_the_layout_holds() {
        let g = interior(
            &[1101, 1103, 1325],
            &[(1101, &[1400, 1325, 1500, 1103]), (1103, &[]), (1325, &[])],
        );
        let all_three = RoomMask(RoomMask::from_index(0).0 | RoomMask::from_index(1).0 | RoomMask::from_index(2).0);
        assert_eq!(g.seen_from(1101), all_three);
    }

    /// The seen half holds the own bit and the listed rooms' bits and nothing else: a room not on the list is not seen,
    /// though it lists the viewer (the masks are one-way).
    #[test]
    fn build_visibility_masks_sees_no_room_off_the_list() {
        let g = interior(&[1101, 1103, 1325], &[(1101, &[1325]), (1103, &[1101]), (1325, &[])]);
        assert_eq!(
            g.seen_from(1101),
            RoomMask(RoomMask::from_index(0).0 | RoomMask::from_index(2).0)
        );
        assert!(!g.seen_from(1101).intersects(g.own_of(1103)));
        assert!(g.seen_from(1103).intersects(g.own_of(1101)));
    }

    /// From `at` to `to` as a walker gets there: by the ray at `to` (`None`), or by its controller (`Some`), stepped
    /// 0.1 m a frame from where its feet are, as walk.rs steps it, at most as many frames as the way needs and five
    /// more.
    fn walk_to(ground: &Ground, at: [f32; 3], to: [f32; 2], capsule: Option<Controller>) -> [f32; 3] {
        let Some(capsule) = capsule else {
            return [to[0], to[1], ground.walk_height(at, to)];
        };
        let mut feet = at;
        let mut slide = controller::Slide::default();
        let frames = ((to[0] - at[0]).hypot(to[1] - at[1]) / 0.1).ceil() as u32 + 5;
        for _ in 0..frames {
            let way = [to[0] - feet[0], to[1] - feet[1]];
            let left = way[0].hypot(way[1]);
            if left < 1e-4 {
                break;
            }
            let pace = left.min(0.1);
            let next = [feet[0] + way[0] / left * pace, feet[1] + way[1] / left * pace];
            feet = ground
                .controller_step(feet, next, capsule, &[], &mut slide, 1.0 / 30.0)
                .feet
                .to_array();
        }
        feet
    }

    /// Ostagar's tower ramp at night (ost000a, #72): walked up from its foot, the walker stays on the ramp's surface
    /// (15.8 m at its top). By the ray along the straight line in long steps, as a slow frame or a follower running to
    /// catch up takes them; by a hero's controller along the walk grid's path (the straight line runs into the ramp's
    /// wall, which the controller does not walk through).
    #[test]
    fn a_walker_climbs_ostagars_ramp_in_long_steps() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let ground = crate::test_support::shared_ground("ost000a").expect("scene");
        let (start, end) = ([648.0f32, 278.0], [667.0f32, 238.2]);
        let mut at = [start[0], start[1], ground.height([start[0], start[1], 9.1])];
        let steps = 25;
        for i in 1..=steps {
            let t = i as f32 / steps as f32;
            let next = [start[0] + (end[0] - start[0]) * t, start[1] + (end[1] - start[1]) * t];
            at = walk_to(&ground, at, next, None);
        }
        assert!((at[2] - 15.8).abs() < 0.5, "the ray ended at {at:?}");
        let grid = crate::movement::walkgrid::read(&install.read("ost000a.arl").expect("arl")).expect("grid");
        let path = grid
            .find_path(
                Vec2::from_array(start).core(),
                Vec2::from_array(end).core(),
                Some(&crate::movement::walkgrid::SceneOf(Some(&ground))),
                &mut paragon_core::random::Randoms::default(),
            )
            .expect("a path up the ramp");
        let capsule = Some(Controller::new(1.7, 0.5));
        let mut at = [start[0], start[1], ground.height([start[0], start[1], 9.1])];
        for point in &path[1..] {
            at = walk_to(&ground, at, [point.x, point.y], capsule);
        }
        assert!((at[2] - 15.8).abs() < 0.5, "the controller ended at {at:?}");
        assert!(
            (at[0] - end[0]).hypot(at[1] - end[1]) < 0.1,
            "the controller ended at {at:?}"
        );
        // Put below the ramp, as the followers of paragon-agent-2's run were (z 0.8 under a surface at
        // 15.75 m), GroundHeight's second ray brings it back onto the ramp.
        let up = ground.height([668.8, 238.3, 0.8]);
        assert!((up - 15.75).abs() < 0.2, "GroundHeight from below gave {up}");
        // Below every layer at (646, 275) (2.3 to 9.3 m), the nearest to the input z wins: 2.3.
        let low = ground.height([646.0, 275.0, 0.5]);
        assert!((low - 2.3).abs() < 0.2, "GroundHeight from below gave {low}");
    }

    /// The Circle tower's first floor stair (lak303d, bhm100ar_tower_level_1), walked up by an elf hero in the game
    /// (Eluvian, 2026-10-23: an `order` move from (4, 3) to the landing, the position polled; every 12th sample here):
    /// a hero's controller walked to the same points keeps to the game's xy and z within centimetres (#72). The ray
    /// alone was 2.6 cm off on average along this walk.
    #[test]
    fn a_hero_climbs_the_tower_stair_as_the_game_has_it() {
        let Some(ground) = crate::test_support::shared_ground("lak303d") else {
            return;
        };
        let track: [[f32; 3]; 15] = [
            [4.017, 3.053, 0.528],
            [4.237, 3.350, 0.319],
            [4.920, 4.224, 0.420],
            [5.510, 4.920, 0.886],
            [6.056, 5.565, 1.319],
            [6.605, 6.214, 1.753],
            [7.151, 6.859, 2.185],
            [7.679, 7.452, 2.593],
            [8.252, 8.067, 3.024],
            [8.830, 8.687, 3.459],
            [9.405, 9.305, 3.892],
            [9.981, 9.923, 4.325],
            [10.559, 10.543, 4.760],
            [11.116, 11.116, 5.170],
            [11.236, 11.236, 5.257],
        ];
        // An elf in the active party: apr_base Height 1.6, PerSpace 0.35.
        let capsule = Some(Controller::new(1.6, 0.35));
        let mut at = track[0];
        let mut sum = 0.0;
        for game in &track[1..] {
            at = walk_to(&ground, at, [game[0], game[1]], capsule);
            let z = at[2];
            assert!((z - game[2]).abs() < 0.12, "at {game:?} the capsule gave {at:?}");
            // Nothing on the stair stops it: its xy is the game's.
            assert!(
                (at[0] - game[0]).hypot(at[1] - game[1]) < 0.02,
                "at {game:?} the capsule was at {at:?}"
            );
            sum += (z - game[2]).abs();
        }
        let mean = sum / (track.len() - 1) as f32;
        assert!(mean < 0.03, "mean |dz| {mean}");
    }

    /// The Circle tower's first floor (lak303d) is closed by walls: a hero's controller ordered 30 m away along each
    /// axis from the foot of the stair stops inside it, its capsule clear of every shape there (#72).
    #[test]
    fn the_tower_walls_stop_a_walker() {
        let Some(ground) = crate::test_support::shared_ground("lak303d") else {
            return;
        };
        let capsule = Controller::new(1.6, 0.35);
        let start = [4.017, 3.053, 0.528];
        for (dx, dy) in [(30.0, 0.0), (-30.0, 0.0), (0.0, 30.0), (0.0, -30.0)] {
            let end = walk_to(&ground, start, [start[0] + dx, start[1] + dy], Some(capsule));
            let gone = (end[0] - start[0]).hypot(end[1] - start[1]);
            assert!(gone < 29.0, "walked through toward ({dx}, {dy}): {end:?}");
            assert!(
                !ground.overlaps_capsule(end, capsule.radius, capsule.height, capsule.above),
                "ended inside a shape toward ({dx}, {dy}): {end:?}"
            );
        }
    }

    /// #308: Eluvian's camera.position is the raw orbit. Vanilla's rendered eye,
    /// recovered from ten projected world points, is (5.308014, 3.053, 2.539066).
    /// The wall pulls the actual camera in; PhysX 5 matches within three centimetres.
    #[test]
    fn the_tower_stair_camera_matches_vanillas_rendered_eye() {
        let Some(ground) = crate::test_support::shared_ground("lak303d") else {
            return;
        };
        let from = [4.017, 3.053, 2.069175];
        let to = [6.836078, 3.053, 3.095235];
        let hit = ground
            .camera_sweep(from, to, 0.25, 0x1024)
            .expect("the wall pulls the camera in");
        let vanilla = Vec3::new(5.308_014, 3.053, 2.539_066);
        assert!(
            Vec3::from(hit).distance(vanilla) < 0.04,
            "rendered eye {vanilla:?}, PhysX touch {hit:?}"
        );
    }

    /// WalkLine (0x00685920, #266): the lines from the foot of the Circle tower's first stair 30 m out along each axis
    /// meet the tower's walls; a short line across the floor there meets nothing.
    #[test]
    fn the_physics_walk_line_is_stopped_by_walls() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let ground = crate::test_support::shared_ground("lak303d").expect("scene");
        let grid = crate::movement::walkgrid::read(&install.read("lak303d.arl").expect("arl")).expect("grid");
        let start = Vec3::new(4.017, 3.053, 0.528);
        for (dx, dy) in [(30.0, 0.0), (-30.0, 0.0), (0.0, 30.0), (0.0, -30.0)] {
            let end = start + Vec3::new(dx, dy, 0.0);
            assert!(
                !ground.walk_line(start, end, 0.3, WALK_SEGMENT_LIFT, grid.clearance),
                "a line through the wall toward ({dx}, {dy})"
            );
        }
        let near = Vec3::new(3.8, 2.75, 0.528);
        assert!(ground.walk_line(start, near, 0.3, WALK_SEGMENT_LIFT, grid.clearance));
    }

    /// An empty scene but for one post ([`add_post`]) standing at `at` on z 0.
    fn post(at: [f32; 2]) -> Ground {
        let g = scene(&[]);
        add_post(&g, [at[0], at[1], 0.0]);
        g
    }

    /// `Vector3::DivideScalar` (0x004D47E0) by WalkLine's 2.0 (0x00AE1998) multiplies by the float reciprocal 0.5,
    /// exactly a half: the side lines run exactly `radius` / 2 to either side, so a post there blocks the walk and one
    /// just beyond it, or at the whole radius, does not.
    #[test]
    fn divide_scalar_puts_walk_lines_sides_half_the_radius_out() {
        let (from, to) = (Vec3::ZERO, Vec3::new(0.0, 20.0, 0.0));
        let walks = |x: f32| post([x, 10.0]).walk_line(from, to, 1.0, WALK_SEGMENT_LIFT, 1.0);
        assert!(walks(5.0), "a post far aside");
        assert!(!walks(0.5), "on the side at radius / 2");
        assert!(!walks(-0.5), "on the other side at -radius / 2");
        assert!(walks(0.55), "just beyond the half");
        assert!(walks(-0.55));
        assert!(walks(1.0), "at the whole radius");
    }

    /// 0x004D47E0 scales x, y and z each by the same reciprocal: the side offset keeps the unit perpendicular's
    /// direction, its length the radius halved, on a diagonal as on an axis; only the three lines are tested, nothing
    /// between them.
    #[test]
    fn divide_scalar_keeps_the_side_offsets_direction() {
        let (from, to) = (Vec3::ZERO, Vec3::new(10.0, 10.0, 0.0));
        let walks = |x: f32, y: f32| post([x, y]).walk_line(from, to, 2.0, WALK_SEGMENT_LIFT, 1.0);
        let h = std::f32::consts::FRAC_1_SQRT_2;
        // (-dy, dx) of the unit direction, times 2, halved: (-0.7071, 0.7071) and its negation.
        assert!(!walks(5.0, 5.0), "the middle line");
        assert!(!walks(5.0 - h, 5.0 + h), "the left side line");
        assert!(!walks(5.0 + h, 5.0 - h), "the right side line");
        assert!(walks(5.0 - h / 2.0, 5.0 + h / 2.0), "between the middle and a side");
        assert!(walks(5.0 - 2.0 * h, 5.0 + 2.0 * h), "at the whole radius");
    }

    /// `CCArea::WalkLine` 0x00685920: z is cleared before the direction is made unit (0x00685957) and the offset's z is
    /// r * 0.0 (0x006859A8): a line that climbs keeps its side lines radius / 2 aside in x and y, at the centre line's
    /// heights, so a post there blocks it and one just beyond does not.
    #[test]
    fn walk_line_offsets_a_climbing_line_flat() {
        let (from, to) = (Vec3::ZERO, Vec3::new(0.0, 20.0, 1.0));
        let walks = |x: f32| post([x, 10.0]).walk_line(from, to, 1.0, WALK_SEGMENT_LIFT, 1.0);
        assert!(!walks(0.5), "the left side line");
        assert!(!walks(-0.5), "the right side line");
        assert!(walks(0.55), "just beyond the half");
        assert!(walks(-0.55));
    }

    /// 0x006859DD and 0x00685A1A: the centre, the left and the right lines are cast in turn, the first that fails
    /// answering for the walk: a post on any one of them, or on two, fails it; with none it is clear.
    #[test]
    fn walk_line_fails_on_the_first_blocked_line() {
        let (from, to) = (Vec3::ZERO, Vec3::new(0.0, 20.0, 0.0));
        let posts = |xs: &[f32]| {
            let g = scene(&[]);
            for &x in xs {
                add_post(&g, [x, 10.0, 0.0]);
            }
            g.walk_line(from, to, 1.0, WALK_SEGMENT_LIFT, 1.0)
        };
        assert!(posts(&[]), "nothing on any line");
        assert!(!posts(&[0.0]), "the centre");
        assert!(!posts(&[-0.5]), "the left side alone: (-dy, dx) of +y is -x");
        assert!(!posts(&[0.5]), "the right side alone");
        assert!(!posts(&[-0.5, 0.5]), "both sides");
        assert!(posts(&[-0.25, 0.25]), "between the lines");
    }

    /// 0x00451A30: ends the same in x and y make a direction of squared length 1e-6 or less, which Normalized answers
    /// with (1, 0, 0); the side lines are then radius / 2 out along y and the walk is still cast. A box across the
    /// vertical side line at y = radius / 2 fails it; the same box at x = radius / 2 does not.
    #[test]
    fn walk_line_with_no_flat_length_offsets_along_y() {
        const RADIUS: f32 = 4.0;
        const CLIMB: f32 = 10.0;
        let (from, to) = (Vec3::new(0.0, 0.0, -2.0), Vec3::new(0.0, 0.0, 2.0));
        let walks = |at: [f32; 3]| boxes_at(&[(OWNER, at)]).walk_line(from, to, RADIUS, WALK_SEGMENT_LIFT, CLIMB);
        assert!(!walks([0.0, RADIUS / 2.0, 1.0]), "on the +y side line");
        assert!(!walks([0.0, -RADIUS / 2.0, 1.0]), "on the -y side line");
        assert!(walks([RADIUS / 2.0, 0.0, 1.0]), "where an x offset would be");
    }

    /// A walk recorded in the game (Eluvian's `creature` position polled while an `order` move runs; a JSON list of
    /// [seconds, x, y, z]) walked again here over the same xy from the same first z, by the ray and by a capsule, and
    /// the z of each compared with the game's (#72). `PARAGON_TRACK` names the file, `PARAGON_TRACK_LEVEL` the level,
    /// and `PARAGON_TRACK_CAPSULE` "height,personal space" the creature's (an active party member's floors applied by
    /// the caller). Prints the worst and the mean differences.
    #[test]
    #[ignore = "a comparison with a recording of the game"]
    fn a_recorded_walk_again() {
        let (Ok(track), Ok(level)) = (std::env::var("PARAGON_TRACK"), std::env::var("PARAGON_TRACK_LEVEL")) else {
            return;
        };
        let game = std::path::PathBuf::from(crate::GOG_INSTALL);
        let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let ground = Ground::read(&Arc::new(install), &level);
        let samples: Vec<[f32; 4]> =
            serde_json::from_str(&std::fs::read_to_string(&track).expect("track")).expect("json");
        let (h, r) = std::env::var("PARAGON_TRACK_CAPSULE")
            .ok()
            .and_then(|s| {
                s.split_once(',')
                    .map(|(a, b)| (a.trim().parse().ok(), b.trim().parse().ok()))
            })
            .and_then(|(a, b)| a.zip(b))
            .unwrap_or((1.7f32, 0.35f32));
        for (name, capsule) in [("ray", None), ("capsule", Some(Controller::new(h, r)))] {
            let mut at = [samples[0][1], samples[0][2], samples[0][3]];
            let (mut worst, mut sum, mut n) = (0.0f32, 0.0f32, 0u32);
            let mut worst_at = at;
            let mut flat = 0.0f32;
            for s in &samples[1..] {
                at = walk_to(&ground, at, [s[1], s[2]], capsule);
                let z = at[2];
                flat = flat.max((at[0] - s[1]).hypot(at[1] - s[2]));
                let d = (z - s[3]).abs();
                if d > worst {
                    worst = d;
                    worst_at = [s[1], s[2], s[3]];
                }
                sum += d;
                n += 1;
            }
            println!(
                "{name}: {n} samples, mean |dz| {:.3}, worst {worst:.3} at {worst_at:?}, worst xy {flat:.3}",
                sum / n.max(1) as f32
            );
            if std::env::var_os("PARAGON_TRACK_ALL").is_some() {
                let mut at = [samples[0][1], samples[0][2], samples[0][3]];
                for s in &samples[1..] {
                    at = walk_to(&ground, at, [s[1], s[2]], capsule);
                    println!(
                        "  {:8.3} {:8.3} game {:7.3} here {:8.3} {:8.3} {:7.3}",
                        s[1], s[2], s[3], at[0], at[1], at[2]
                    );
                }
            }
        }
    }

    /// #288's cost, measured (ignored: a timing, run by hand with --ignored --nocapture): a controller move in
    /// Denerim's market with its placeables in, steady, right after the controller scene is dropped (a rebuild of every
    /// level mesh actor and solid), and right after a kinematic node's pose changes (a pressure plate's idle bobbing
    /// it).
    #[test]
    #[ignore]
    fn controller_move_after_a_reset_and_after_a_node_pose() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = crate::world::area::Area::read(&install, "den200ar_market").expect("area");
        let ground = Ground::read(&install, &area.layout);
        let mut props = Vec::new();
        for (id, placed) in area.placeables.iter().enumerate() {
            let Some(model) = crate::world::area::placeable_model(&install, &placed.template) else {
                continue;
            };
            let Some((phy, mmh)) = model_shapes(&install, &model.to_ascii_lowercase()) else {
                continue;
            };
            if let Some(prop) = ground.add_placeable(
                id as u32,
                &phy,
                &mmh,
                placed.at.to_array(),
                placed.turn.to_array(),
                true,
                false,
            ) {
                props.push(prop);
            }
        }
        let feet = area.creatures.first().or(area.waypoints.first()).expect("a place").at;
        // A pressure plate beside the place stands in for any looping kinematic idle.
        let (phy, mmh) = model_shapes(&install, "plc_pressure01_0").expect("the plate");
        let plate = add(&ground, 9999, &phy, &mmh, (feet + Vec3::X * 3.0).to_array(), false);
        let node = ground
            .kinematic_nodes(plate)
            .first()
            .map(|n| n.key.clone())
            .expect("the plate is kinematic");
        let capsule = Controller::new(1.8, 0.35);
        let step = |ground: &Ground| {
            let mut slide = controller::Slide(0.0);
            let at = std::time::Instant::now();
            ground.controller_step(
                feet.to_array(),
                [feet.x + 0.1, feet.y],
                capsule,
                &[],
                &mut slide,
                1.0 / 30.0,
            );
            at.elapsed().as_secs_f64() * 1000.0
        };
        let median = |mut v: Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        step(&ground);
        let steady = median((0..9).map(|_| step(&ground)).collect());
        let reset = median(
            (0..9)
                .map(|_| {
                    if let Ok(mut c) = ground.0.collision.write() {
                        c.set_prop_enabled(plate, false);
                        c.set_prop_enabled(plate, true);
                    }
                    step(&ground)
                })
                .collect(),
        );
        let posed = median(
            (0..9)
                .map(|i| {
                    ground.set_node_pose(plate, &node, Quat::IDENTITY, Vec3::Z * (0.01 * i as f32));
                    step(&ground)
                })
                .collect(),
        );
        println!(
            "den200ar_market, {} placeable props: a move {steady:.3} ms steady, {reset:.3} ms after a reset, \
             {posed:.3} ms after a node pose",
            props.len()
        );
    }

    /// The foot of the Circle tower's first stair (lak303d), on its floor.
    const TOWER_FLOOR: [f32; 2] = [4.017, 3.053];

    /// The Circle tower's first floor, its own scene (a room once cast is kept by the scene, so a test that casts reads
    /// its own); none where the game is not installed.
    fn tower() -> Option<(Arc<Index>, Ground)> {
        let install = crate::test_support::install()?;
        let ground = Ground::read(&install, "lak303d");
        Some((install, ground))
    }

    /// An area and, in it, a creature and a waypoint at `at`.
    fn creature_and_waypoint(at: [f32; 3]) -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO.core());
        let creature = w.add(ObjectType::Creature, "c", "c", area, CoreVec3::from_array(at));
        w.model_state_mut(creature).unwrap().appearance = 1;
        let waypoint = w.add(ObjectType::Waypoint, "w", "w", area, CoreVec3::from_array(at));
        (w, creature, waypoint)
    }

    /// A creature's `GetHeight(0)` as the install gives it (`CCCreature::GetHeight` 0x006A1A30).
    fn creature_height(install: &Index, w: &World, id: u32) -> f32 {
        let data = InstallData::new(install, None);
        paragon_core::world::objects::get_height(w, &data, id, true)
    }

    /// A z at the tower's floor spot where the room a point there finds differs from the one a point `h` above it
    /// finds: under the floor, where only the raised point is over it.
    fn where_a_raise_of(g: &Ground, h: f32) -> f32 {
        let [x, y] = TOWER_FLOOR;
        let floor = g.height([x, y, 1.0]);
        (0..140)
            .map(|i| floor + 1.0 - i as f32 * 0.05)
            .find(|&z| g.room_at([x, y, z]) != g.room_at([x, y, z + h]))
            .expect("a z under the floor where the raise changes the room")
    }

    /// `CCObject::UpdateRoom` 0x00695D8C: an object `GetArea` (0x00695CD0) finds no area for (its area id naming
    /// nothing, the module or an object that is not an area) is given no room (`SetRoom(0)` at 0x00695DD0); one in an
    /// area is given the one `RoomAt` finds, here the layout chunk an empty scene answers.
    #[test]
    fn update_room_gives_no_room_to_an_object_in_no_area() {
        let (mut w, a, _) = two();
        let g = scene(&[]);
        assert_eq!(g.room_of(&w, a), Some(LAYOUT_CHUNK), "in its area");
        let module = w.module();
        let other = w.add(ObjectType::Creature, "o", "o", module, Vec3::ZERO.core());
        for (area, why) in [
            (OBJECT_INVALID, "an area id naming nothing"),
            (module, "the module is not an area"),
            (other, "a creature is not an area"),
        ] {
            w.put_in_area(a, area);
            let g = scene(&[]);
            assert_eq!(g.room_of(&w, a), None, "{why}");
        }
    }

    /// 0x00695DCD: the area is asked each time, before any room kept for the place: an object that stays where it is
    /// but leaves its area has no room any more, and has one again once back in it.
    #[test]
    fn update_room_drops_the_room_of_an_object_that_leaves_its_area_where_it_stands() {
        let (mut w, a, _) = two();
        let area = w.place(a).unwrap().area;
        let g = scene(&[]);
        assert_eq!(g.room_of(&w, a), Some(LAYOUT_CHUNK));
        w.put_in_area(a, OBJECT_INVALID);
        assert_eq!(g.room_of(&w, a), None);
        w.put_in_area(a, area);
        assert_eq!(g.room_of(&w, a), Some(LAYOUT_CHUNK));
    }

    /// 0x00695DBB: only z is raised; the room is `RoomAt` (0x0067B3A0, at 0x00695DC6) of the object's own x and y. An
    /// object with no height (a waypoint, `CCObject::GetHeight` 0x0069A030) on the tower's floor is in the room a point
    /// there finds, and moved 30 m along x, in the room of that point.
    #[test]
    fn update_room_finds_the_room_at_the_objects_own_x_and_y() {
        let Some((_, g)) = tower() else { return };
        let [x, y] = TOWER_FLOOR;
        let floor = g.height([x, y, 1.0]);
        let here = [x, y, floor];
        let away = [x + 30.0, y, floor];
        assert_ne!(
            g.room_at(here),
            g.room_at(away),
            "the two places are in different rooms"
        );
        let (mut w, _, waypoint) = creature_and_waypoint(here);
        assert_eq!(g.room_of(&w, waypoint), Some(g.room_at(here)));
        assert_ne!(g.room_of(&w, waypoint), Some(LAYOUT_CHUNK), "a room of the tower");
        w.place_mut(waypoint).unwrap().position = CoreVec3::from_array(away);
        assert_eq!(g.room_of(&w, waypoint), Some(g.room_at(away)));
    }

    /// 0x00695DA5-0x00695DBB: the point is raised by the object's `GetHeight(0)`, by class: a creature's appearance
    /// height (`CCCreature::GetHeight` 0x006A1A30); nothing for a waypoint (`CCObject::GetHeight` 0x0069A030) or a
    /// placeable with no model (`CCPlaceable::GetHeight` 0x00750F80, its +0x6C8 never set). Under the tower's floor,
    /// where a raise of the creature's height lifts the point over it, the creature is in the raised point's room and
    /// the others in the unraised one's.
    #[test]
    fn update_room_raises_the_point_by_the_objects_height() {
        let Some((install, g)) = tower() else { return };
        let (probe, creature, _) = creature_and_waypoint([0.0; 3]);
        let h = creature_height(&install, &probe, creature);
        assert!(h > 0.0, "a creature's height: {h}");
        let z = where_a_raise_of(&g, h);
        let [x, y] = TOWER_FLOOR;
        let at = [x, y, z];
        let (mut w, creature, waypoint) = creature_and_waypoint(at);
        let area = w.place(creature).unwrap().area;
        let placeable = w.add(ObjectType::Placeable, "p", "", area, CoreVec3::from_array(at));
        assert_eq!(
            g.room_of(&w, creature),
            Some(g.room_at([x, y, z + h])),
            "the creature: raised by {h}"
        );
        assert_eq!(g.room_of(&w, waypoint), Some(g.room_at(at)), "the waypoint: not raised");
        assert_eq!(
            g.room_of(&w, placeable),
            Some(g.room_at(at)),
            "a placeable with no model: not raised"
        );
    }

    /// `SetRoom` (0x00695D10, at 0x00695DD0) is given the room of where the object stands at the call: a creature on
    /// the tower's floor, moved under it (where its raise no longer reaches the floor's room), then back, is given each
    /// place's room in turn, not the one it had.
    #[test]
    fn update_room_follows_the_object_where_it_moves() {
        let Some((install, g)) = tower() else { return };
        let [x, y] = TOWER_FLOOR;
        let floor = g.height([x, y, 1.0]);
        let (mut w, creature, _) = creature_and_waypoint([x, y, floor]);
        let h = creature_height(&install, &w, creature);
        let on = g.room_of(&w, creature);
        assert_eq!(on, Some(g.room_at([x, y, floor + h])));
        // Far enough under the floor that even the raised point is under it.
        let deep = floor - 30.0;
        w.place_mut(creature).unwrap().position = Vec3::new(x, y, deep).core();
        let under = g.room_of(&w, creature);
        assert_eq!(under, Some(g.room_at([x, y, deep + h])));
        assert_ne!(under, on, "under the floor is not the floor's room");
        w.place_mut(creature).unwrap().position = Vec3::new(x, y, floor).core();
        assert_eq!(g.room_of(&w, creature), on);
    }

    /// `SetRoom` (0x00695D10): given the room it already has (the same room and id, the compares at 0x00695D23 and
    /// 0x00695D2B), nothing changes (0x00695D31 to the return). An object asked again where it stands, and one moved to
    /// another place of the same room (an empty scene's layout chunk everywhere), reads that room each time.
    #[test]
    fn set_room_keeps_the_room_an_object_is_given_again() {
        let (mut w, a, _) = two();
        let g = scene(&[]);
        let room = Some(LAYOUT_CHUNK);
        assert_eq!(g.room_of(&w, a), room);
        assert_eq!(g.room_of(&w, a), room, "asked again where it stands");
        w.place_mut(a).unwrap().position = Vec3::new(3.0, 4.0, 0.0).core();
        assert_eq!(g.room_of(&w, a), room, "moved within the same room");
    }

    /// `CCPlaceable::Update` (0x0074DA40) calls `UpdateRoom` (0x00695D70, at 0x0074DA64) only while the placeable has
    /// no room (+0x150 == -1, the JNZ at 0x0074DA60 skips it): a placeable with none is given the room of where it
    /// stands, here the layout chunk an empty scene answers, and asked again where it stands it keeps that room.
    #[test]
    fn update_0x0074da40_a_placeable_with_no_room_is_given_one_and_keeps_it() {
        let (mut w, a, _) = two();
        let area = w.place(a).unwrap().area;
        let placeable = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO.core());
        let g = scene(&[]);
        let room = Some(LAYOUT_CHUNK);
        assert_eq!(g.room_of(&w, placeable), room, "none yet: found");
        assert_eq!(g.room_of(&w, placeable), room, "it has one: kept");
    }

    /// A GFF4 field's flag: a list (DAOLib dao/core/Gff4.h `kList`).
    const GFF_LIST: u32 = 0x8000;
    /// A GFF4 field's flag: a struct (Gff4.h `kStruct`).
    const GFF_STRUCT: u32 = 0x4000;
    /// GFF4 types (Gff4.h `Type`): U8, U32, Vector3.
    const GFF_U8: u32 = 0;
    const GFF_U32: u32 = 4;
    const GFF_VECTOR3: u32 = 10;
    /// The `.phy` fields DAOLib's `ShapesOf` reads (dao/core/Collision.cpp): a node's children, a shape's type,
    /// position, Placeables flag and type struct, a box's half-extents.
    const PHY_CHILDREN: u32 = 6999;
    const PHY_SHAPE_TYPE: u32 = 6058;
    const PHY_SHAPE_POSITION: u32 = 6061;
    const PHY_MASK_PLACEABLES: u32 = 6067;
    const PHY_TYPE_STRUCT: u32 = 6998;
    const PHY_BOX_DIM: u32 = 6071;
    /// A `.phy` shape's type: a sphere, a box (DAOLib `Kind::Sphere`, `Kind::Box`).
    const PHY_SPHERE: u32 = 1;
    const PHY_BOX: u32 = 2;
    /// Fixture: each test box's half-extent.
    const HALF_EXTENT: f32 = 0.5;
    /// Fixture: the creature's controller.
    const CAPSULE: Controller = Controller {
        radius: 0.3,
        height: 1.0,
        above: 0.8,
    };
    /// Fixture: the placeable's object id.
    const OWNER: u32 = 7;

    /// A `.phy` as the game lays one out: the top node's children are actors (`cobj`), each holding one box of the
    /// Placeables group at its position, half-extent `HALF_EXTENT` on every axis.
    fn phy_of_actors(boxes: &[[f32; 3]]) -> Vec<u8> {
        phy_of_shapes(&boxes.iter().map(|&at| (PHY_BOX, at, true)).collect::<Vec<_>>())
    }

    /// [`phy_of_actors`] with each shape's type and Placeables flag (MMHShapeCollisionMaskPlaceables) given: a shape
    /// without the flag has no mask at all, and one of another type keeps the box's struct, which its type passes over.
    fn phy_of_shapes(shapes: &[(u32, [f32; 3], bool)]) -> Vec<u8> {
        type Field = (u32, u32, u32);
        let templates: [(&[u8; 4], u32, &[Field]); 4] = [
            (b"ROOT", 4, &[(PHY_CHILDREN, 1 | ((GFF_LIST | GFF_STRUCT) << 16), 0)]),
            (b"cobj", 4, &[(PHY_CHILDREN, 2 | ((GFF_LIST | GFF_STRUCT) << 16), 0)]),
            (
                b"shap",
                32,
                &[
                    (PHY_SHAPE_TYPE, GFF_U32, 0),
                    (PHY_SHAPE_POSITION, GFF_VECTOR3, 4),
                    (PHY_MASK_PLACEABLES, GFF_U8, 16),
                    (PHY_TYPE_STRUCT, 3 | (GFF_STRUCT << 16), 20),
                ],
            ),
            (b"boxs", 12, &[(PHY_BOX_DIM, GFF_VECTOR3, 0)]),
        ];
        let mut data = Vec::new();
        let u32s = |d: &mut Vec<u8>, v: u32| d.extend_from_slice(&v.to_le_bytes());
        u32s(&mut data, 4);
        u32s(&mut data, shapes.len() as u32);
        let shapes_at = 8 + 4 * shapes.len();
        for i in 0..shapes.len() {
            u32s(&mut data, (shapes_at + i * 36) as u32);
        }
        for (kind, at, placeables) in shapes {
            u32s(&mut data, 1);
            u32s(&mut data, *kind);
            for v in at {
                data.extend_from_slice(&v.to_le_bytes());
            }
            data.extend_from_slice(&[u8::from(*placeables), 0, 0, 0]);
            for _ in 0..3 {
                data.extend_from_slice(&HALF_EXTENT.to_le_bytes());
            }
        }
        let mut b = b"GFF V4.0PC  PHY V0.1".to_vec();
        b.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            b.extend_from_slice(label);
            b.extend_from_slice(&(list.len() as u32).to_le_bytes());
            b.extend_from_slice(&(fields_at as u32).to_le_bytes());
            b.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        b.extend_from_slice(&fields);
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(&data);
        b
    }

    /// The trigger boxes of a placeable of `boxes` (one actor each, at the origin) a creature at `feet` overlaps.
    fn triggers_met(boxes: &[[f32; 3]], feet: [f32; 3]) -> HashSet<(u32, u32)> {
        let g = scene(&[]);
        add(&g, OWNER, &phy_of_actors(boxes), &[], [0.0; 3], false);
        g.box_overlaps(CAPSULE, feet, TRIGGER_MARGIN, &|_| true)
    }

    /// The group a `.phy` shape's Placeables flag puts it in: bit 2 (`shr edx, 2; test dl, 1` at 0x005D1F13).
    const PLACEABLES_GROUP: u32 = 0x4;

    /// A scene holding, for each `(owner, at)`, a placeable of one box of half-extent `HALF_EXTENT` centred at `at`.
    fn boxes_at(placed: &[(u32, [f32; 3])]) -> Ground {
        let g = scene(&[]);
        for &(owner, at) in placed {
            add(&g, owner, &phy_of_actors(&[[0.0; 3]]), &[], at, true);
        }
        g
    }

    /// Fixture: a segment along x, from the origin to 20 m out.
    const SEGMENT: ([f32; 3], [f32; 3]) = ([0.0; 3], [20.0, 0.0, 0.0]);

    /// `CCArea::IsSegmentClear` (0x0067C530): the scene's closest-hit ray under 0x24 (PUSH 0x24 at 0x0067C5C7) meeting
    /// nothing between the ends is clear (0x0067C5E0): an empty scene, and boxes off the segment or past its end.
    #[test]
    fn is_segment_clear_0x0067c530_a_segment_meeting_nothing_is_clear() {
        assert_eq!(SIGHT_MASK, 0x24);
        assert!(scene(&[]).ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
        let aside = boxes_at(&[(OWNER, [10.0, 5.0, 0.0]), (8, [30.0, 0.0, 0.0])]);
        assert!(aside.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
    }

    /// 0x0067C5DE: a placeable's shape (group 0x4) or static geometry (group 0x20: a tree's collision object, mask
    /// 0x01001020) on the segment makes it not clear, from either end.
    #[test]
    fn is_segment_clear_0x0067c530_a_placeable_or_static_geometry_blocks() {
        let placeable = boxes_at(&[(OWNER, [10.0, 0.0, 0.0])]);
        assert!(!placeable.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
        assert!(!placeable.ray_clear(SEGMENT.1, SEGMENT.0, SIGHT_MASK));
        let level = scene(&[]);
        assert!(level.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
        assert!(level.add_trees(&one_tree()) > 0);
        assert!(!level.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
    }

    /// PUSH 0x24 at 0x0067C5C7: a shape in neither group 0x4 nor 0x20 (here a creature's group 0x2 with Walkable
    /// 0x02000000) does not block the segment; the same shape put in the Placeables group does.
    #[test]
    fn is_segment_clear_0x0067c530_a_shape_outside_the_mask_does_not_block() {
        let g = scene(&[]);
        let prop = add(&g, OWNER, &phy_of_actors(&[[0.0; 3]]), &[], [10.0, 0.0, 0.0], true);
        let set = |mask: u32| g.0.collision.write().unwrap().set_prop_mask(prop, mask);
        set(0x2 | 0x0200_0000);
        assert!(g.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
        set(PLACEABLES_GROUP);
        assert!(!g.ray_clear(SEGMENT.0, SEGMENT.1, SIGHT_MASK));
    }

    /// FindPerceptionNewcomers (0x006B8540) casts it between the two creatures' eyes, each `EYE_HEIGHT` (1.8) above its
    /// place (`Ground::sees`): a box low between them, its top under the eyes, does not block; one at eye height does.
    #[test]
    fn is_segment_clear_0x0067c530_the_perception_ray_runs_between_the_eyes() {
        let (w, a, b) = two_apart(20.0);
        let low = boxes_at(&[(OWNER, [10.0, 0.0, 0.0])]);
        assert!(low.sees(&w, a, b));
        let at_eye = boxes_at(&[(OWNER, [10.0, 0.0, paragon_core::game::combat::perception::EYE_HEIGHT])]);
        assert!(!at_eye.sees(&w, a, b));
    }

    /// A scene, chunked or not, holding for each `(top, groups)` a box of half-extent `HALF_EXTENT` under the origin's
    /// column whose top face is at `top`, its shape in `groups`.
    fn floors(chunked: bool, boxes: &[(f32, u32)]) -> Ground {
        let g = scene_of(chunked, &[]);
        for (i, &(top, groups)) in boxes.iter().enumerate() {
            let prop = add(
                &g,
                OWNER + i as u32,
                &phy_of_actors(&[[0.0; 3]]),
                &[],
                [0.0, 0.0, top - HALF_EXTENT],
                true,
            );
            g.0.collision.write().unwrap().set_prop_mask(prop, groups);
        }
        g
    }

    /// GroundHeight's z at the origin's column from `z`, none where it finds no ground.
    fn ground_z(g: &Ground, z: f32) -> Option<f32> {
        g.ground_height([0.0, 0.0, z]).map(|h| h.point[2])
    }

    fn near(a: Option<f32>, b: f32) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-3)
    }

    /// `CCArea::GroundHeight` (0x00685430), an area not chunked: ray 1 under Walkable 0x02000000 (0x00685592) from 3 m
    /// up takes its closest hit, Nonwalkable or not (0x006855AF): a Walkable floor in no 0x24 group, which ray 2 could
    /// not meet, is the ground, and so is one also Nonwalkable.
    #[test]
    fn ground_height_0x00685430_an_area_not_chunked_takes_ray_1s_walkable_hit() {
        let walkable = floors(false, &[(0.0, WALKABLE)]);
        assert!(near(ground_z(&walkable, 0.5), 0.0));
        let also_nonwalkable = floors(false, &[(0.0, WALKABLE | NONWALKABLE)]);
        assert!(near(ground_z(&also_nonwalkable, 0.5), 0.0));
        // In a chunked area the same floor is in neither ray's mask (0x24): no ground.
        assert_eq!(ground_z(&floors(true, &[(0.0, WALKABLE)]), 0.5), None);
    }

    /// 0x00685563-0x0068558B: in a chunked area ray 1 casts under 0x24 and its closest hit is the ground unless it is
    /// Nonwalkable; a Nonwalkable one sends it to ray 2, which takes the walkable floor below.
    #[test]
    fn ground_height_0x00685430_a_chunked_area_takes_ray_1s_hit_unless_nonwalkable() {
        let ground = floors(true, &[(0.0, PLACEABLES_GROUP)]);
        assert!(near(ground_z(&ground, 0.5), 0.0));
        let roofed = floors(true, &[(0.0, PLACEABLES_GROUP | NONWALKABLE), (-2.0, PLACEABLES_GROUP)]);
        assert!(near(ground_z(&roofed, 0.5), -2.0));
    }

    /// 0x006855B5-0x006856B3: ray 2, from 100 m up under 0x24 in every area, takes of its hits the one whose z is
    /// nearest the input z: from 0 the floor at -2 over the one at 5, from 3 the one at 5 over the one at -2.
    #[test]
    fn ground_height_0x00685430_ray_2_takes_the_hit_nearest_the_input_z() {
        assert_eq!(RAY2_LIFT, 100.0);
        // In no Walkable group: ray 1 of an area not chunked meets neither.
        let two = floors(
            false,
            &[
                (5.0, PLACEABLES_GROUP),
                (-2.0, PLACEABLES_GROUP),
                (-8.0, PLACEABLES_GROUP),
            ],
        );
        assert!(near(ground_z(&two, 0.0), -2.0));
        assert!(near(ground_z(&two, 3.0), 5.0));
        assert!(near(ground_z(&two, -7.0), -8.0));
    }

    /// 0x0068564D: ray 2 passes over every Nonwalkable hit: the walkable floor far below is taken over a nearer
    /// Nonwalkable one, and with Nonwalkable hits alone there is no ground.
    #[test]
    fn ground_height_0x00685430_ray_2_passes_over_nonwalkable_hits() {
        let nonwalkable = PLACEABLES_GROUP | NONWALKABLE;
        let below = floors(false, &[(0.0, nonwalkable), (-5.0, PLACEABLES_GROUP)]);
        assert!(near(ground_z(&below, 0.0), -5.0));
        assert_eq!(ground_z(&floors(false, &[(0.0, nonwalkable)]), 0.0), None);
        assert_eq!(ground_z(&floors(true, &[(0.0, nonwalkable)]), 0.0), None);
    }

    /// 0x0068571D-0x0068576D: a ground hit answers its point's z and its normal (a box's top face: up), not the input
    /// z.
    #[test]
    fn ground_height_0x00685430_a_hit_gives_its_z_and_normal() {
        let g = floors(false, &[(1.0, WALKABLE)]);
        let hit = g.ground_height([0.0, 0.0, 2.0]).expect("the floor");
        assert!((hit.point[2] - 1.0).abs() < 1e-3);
        assert!((hit.normal[2] - 1.0).abs() < 1e-3, "{:?}", hit.normal);
        assert!((g.height([0.0, 0.0, 2.0]) - 1.0).abs() < 1e-3);
    }

    /// 0x0068546A, 0x00685770: with no ground found the input z is answered and no hit (the found flag clear).
    #[test]
    fn ground_height_0x00685430_no_ground_keeps_the_input_z() {
        for chunked in [false, true] {
            let g = floors(chunked, &[]);
            assert!(g.ground_height([0.0, 0.0, 4.0]).is_none());
            assert_eq!(g.height([0.0, 0.0, 4.0]), 4.0);
        }
        // Beside the floor's column: nothing under the point.
        let g = floors(false, &[(0.0, WALKABLE | PLACEABLES_GROUP)]);
        assert_eq!(g.height([5.0, 0.0, 4.0]), 4.0);
    }

    /// Ray 1 starts `LIFT` (3 m, 0x00AF0C38) above the point: a walkable floor whose top is more than 3 m above is not
    /// met by it, and ray 2 (100 m up) brings a creature below that ground back onto it; one within 3 m is ray 1's.
    #[test]
    fn ground_height_0x00685430_ray_1_starts_3_m_up() {
        assert_eq!(LIFT, 3.0);
        let floor = WALKABLE | PLACEABLES_GROUP;
        // The box from 4 m to 5 m: above ray 1's start, met by ray 2 alone.
        let above = floors(false, &[(5.0, floor)]);
        assert!(near(ground_z(&above, 0.0), 5.0));
        // With a Walkable floor in no 0x24 group under the point ray 1 meets it and ray 2 is not cast.
        let under = floors(false, &[(5.0, floor), (-1.0, WALKABLE)]);
        assert!(near(ground_z(&under, 0.0), -1.0));
        // Within 3 m (the box from 1.5 m to 2.5 m): ray 1 meets its top.
        let within = floors(false, &[(2.5, floor), (-1.0, WALKABLE)]);
        assert!(near(ground_z(&within, 0.0), 2.5));
    }

    /// Fixture: a box's centre height for the ground trace tests.
    const BOX_HIGH: f32 = 5.0;
    /// Fixture: a lower box's centre height.
    const BOX_LOW: f32 = 1.0;

    /// `Actor::TraceGroundHeight` (0x007D8EB0, `GetPhysicsScene` null, JNZ at 0x007D8EF1): a scene with nothing in it
    /// gives no height.
    #[test]
    fn trace_ground_height_0x007d8eb0_an_empty_scene_gives_none() {
        assert_eq!(scene(&[]).trace_ground_height([0.0, 0.0, 0.0], 2.0), None);
        assert_eq!(Ground::empty().trace_ground_height([0.0, 0.0, 0.0], 100.0), None);
    }

    /// 0x007D8F2D..0x007D8F54: the ray starts `range` above the point, at its x and y, and goes straight down under
    /// mask 0x24: a box above the start is not met, one below it is, at its top; the highest of two is the height; a
    /// box off to the side is not met.
    #[test]
    fn trace_ground_height_0x007d8eb0_casts_down_from_range_above_the_point() {
        let g = boxes_at(&[(OWNER, [0.0, 0.0, BOX_HIGH])]);
        let top = BOX_HIGH + HALF_EXTENT;
        assert_eq!(
            g.trace_ground_height([0.0, 0.0, 0.0], 2.0),
            None,
            "the box is above the start"
        );
        let met = g
            .trace_ground_height([0.0, 0.0, 0.0], 10.0)
            .expect("the box below the start");
        assert!((met - top).abs() < 1e-3, "{met}");
        assert_eq!(g.trace_ground_height([3.0, 0.0, 0.0], 10.0), None, "beside the box");
        let two = boxes_at(&[(OWNER, [0.0, 0.0, BOX_HIGH]), (OWNER + 1, [0.0, 0.0, BOX_LOW])]);
        let highest = two.trace_ground_height([0.0, 0.0, 0.0], 10.0).expect("both below");
        assert!((highest - top).abs() < 1e-3, "{highest}");
    }

    /// `CastCursorRay` 0x0070B590 calls `World::Raycast` with mask 0x2607 (0x0070B664) and the selection flag 1
    /// (0x0070B662), which ORs in the selection group: a placeable's shape (group 0x4) is met.
    #[test]
    fn cast_cursor_ray_0x0070b590_casts_under_mask_0x2607_and_the_selection_group() {
        assert_eq!(CURSOR_MASK, 0x2607 | SELECTION);
        assert_ne!(CURSOR_MASK & PLACEABLES_GROUP, 0);
        let g = boxes_at(&[(OWNER, [5.0, 0.0, 0.0])]);
        let hits = g.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]);
        assert_eq!(hits.iter().map(|(_, o)| *o).collect::<Vec<_>>(), [Some(OWNER)]);
    }

    /// Fixture: how many boxes the cap's test lines up, more than the cast keeps.
    const MANY_BOXES: u32 = 40;
    /// Fixture: the first of their owners' ids.
    const FIRST_OWNER: u32 = 100;
    /// Fixture: the spacing of the boxes along the ray.
    const SPACING: f32 = 2.0;

    /// `CastCursorRay` 0x0070B590 hands `World::Raycast` room for 0x20 hits (PUSH 0x20 at 0x0070B673): more shapes on
    /// the ray than that give 32 hits.
    #[test]
    fn cast_cursor_ray_0x0070b590_keeps_at_most_32_hits() {
        let placed: Vec<(u32, [f32; 3])> = (0..MANY_BOXES)
            .map(|i| (FIRST_OWNER + i, [SPACING * (i + 1) as f32, 0.0, 0.0]))
            .collect();
        let g = boxes_at(&placed);
        assert_eq!(g.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]).len(), 0x20);
    }

    /// `CastCursorRay` 0x0070B590 sorts the hits with `World::CompareHitsByCameraDistance` (0x0070B1A0, the qsort at
    /// 0x0070B697): nearest first, whatever order the shapes were put in.
    #[test]
    fn cast_cursor_ray_0x0070b590_orders_the_hits_nearest_first() {
        let g = boxes_at(&[(9, [12.0, 0.0, 0.0]), (8, [4.0, 0.0, 0.0]), (OWNER, [8.0, 0.0, 0.0])]);
        let hits = g.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]);
        assert_eq!(
            hits.iter().map(|(_, o)| *o).collect::<Vec<_>>(),
            [Some(8), Some(OWNER), Some(9)]
        );
        assert!(hits.windows(2).all(|w| w[0].0.distance <= w[1].0.distance));
    }

    /// `World::Raycast` (0x006497A0) keeps one hit for each object (0x006498A0..0x006498D8): a placeable of two boxes
    /// on the ray gives one hit, its nearer.
    #[test]
    fn cast_cursor_ray_0x0070b590_keeps_one_hit_for_each_object() {
        let g = scene(&[]);
        add(
            &g,
            OWNER,
            &phy_of_actors(&[[0.0; 3], [4.0, 0.0, 0.0]]),
            &[],
            [4.0, 0.0, 0.0],
            true,
        );
        let hits = g.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]);
        assert_eq!(
            hits.len(),
            1,
            "{:?}",
            hits.iter().map(|(h, _)| h.distance).collect::<Vec<_>>()
        );
        assert_eq!(hits[0].1, Some(OWNER));
        assert!((hits[0].0.distance - (4.0 - HALF_EXTENT)).abs() < 1e-3);
    }

    /// Fixture: a distance past any camera's far plane.
    const BEYOND_FAR: f32 = 5000.0;

    /// `CastCursorRay` 0x0070B590 hands `World::Raycast` an origin and a direction only (0x0070B669..0x0070B66E): what
    /// lies past the far point is met, and what lies behind the origin is not.
    #[test]
    fn cast_cursor_ray_0x0070b590_runs_on_past_the_far_plane_and_not_behind_its_origin() {
        let far = boxes_at(&[(OWNER, [BEYOND_FAR, 0.0, 0.0])]);
        assert_eq!(
            far.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]).first().map(|(_, o)| *o),
            Some(Some(OWNER))
        );
        let behind = boxes_at(&[(OWNER, [-5.0, 0.0, 0.0])]);
        assert!(behind.cursor_hits([0.0; 3], [1.0, 0.0, 0.0]).is_empty());
    }

    /// Fixture: the sound query's mask (`SoundOcclusionCache::Query` pushes 0x1024 at 0x00A2C847).
    const SOUND_QUERY_MASK: u32 = 0x1024;

    /// `World::CollectRayHits` 0x00648BD0: with no current scene (0x00648BD7) nothing is cast and there are no hits; an
    /// empty scene meets nothing either.
    #[test]
    fn collect_ray_hits_with_no_scene_casts_nothing() {
        assert!(scene(&[]).sound_ray([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]).is_empty());
    }

    /// `World::CollectRayHits` 0x00648BD0 calls the scene's slot 0x18, `RaycastAllSegment` 0x0082E420, under the
    /// query's mask. A placeable's box (whose group is in 0x1024) lying between the ends is met at its distance from
    /// `from`, with its owner. One beyond `to` is not met, and a segment stopping short of the box meets nothing.
    #[test]
    fn collect_ray_hits_meets_what_lies_between_the_ends_under_the_mask() {
        assert_ne!(SOUND_QUERY_MASK & PLACEABLES_GROUP, 0);
        let g = boxes_at(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])]);
        let met = g.sound_ray([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]);
        assert_eq!(met.iter().map(|(_, o)| *o).collect::<Vec<_>>(), [Some(1)], "{met:?}");
        assert!((met[0].0.distance - (3.0 - HALF_EXTENT)).abs() < 1e-3, "{met:?}");
        assert!(
            g.sound_ray([-3.0, 0.0, 0.0], [-1.0, 0.0, 0.0]).is_empty(),
            "short of the box"
        );
        let both = g.sound_ray([-3.0, 0.0, 0.0], [8.0, 0.0, 0.0]);
        assert_eq!(
            both.iter().map(|(_, o)| *o).collect::<Vec<_>>(),
            [Some(1), Some(2)],
            "a longer segment reaches the second, the nearer first"
        );
    }

    /// `RaycastAllSegment` 0x0082E420 under `CollectRayHits` 0x00648BD0: a segment whose squared length is 1e-6
    /// (0x00B26DD8) or less is not cast (0x0082E4BD-0x0082E4C4), so a sound's ray that short meets nothing, even
    /// across a box's face. One just longer meets the box.
    #[test]
    fn collect_ray_hits_casts_no_segment_of_squared_length_1e_6_or_less() {
        let g = boxes_at(&[(OWNER, [0.0; 3])]);
        let face = HALF_EXTENT;
        // 0.0008 m across the face: squared 6.4e-7.
        assert!(
            g.sound_ray([face + 0.0004, 0.0, 0.0], [face - 0.0004, 0.0, 0.0])
                .is_empty()
        );
        assert!(g.sound_ray([face, 0.0, 0.0], [face, 0.0, 0.0]).is_empty(), "no length");
        // 0.002 m across it: squared 4e-6.
        let met = g.sound_ray([face + 0.001, 0.0, 0.0], [face - 0.001, 0.0, 0.0]);
        assert_eq!(met.iter().map(|(_, o)| *o).collect::<Vec<_>>(), [Some(OWNER)]);
    }

    /// `CollectRayHits` 0x00648BD0 passes the query's flag of 1 (0x00A2C845) on to the report's +0x30, so
    /// `RaycastReportAll::onHit` (0x00828612) works out the edge angle of a box it meets: above 0 for a ray striking
    /// inside a face, off the box's centre line, and at most 45.
    #[test]
    fn collect_ray_hits_gives_a_box_hit_its_edge_angle() {
        let g = boxes_at(&[(OWNER, [0.0; 3])]);
        let met = g.sound_ray([-3.0, 0.2, 0.1], [3.0, 0.2, 0.1]);
        let angle = met.first().expect("the box").0.edge_angle;
        assert!(angle > 0.0 && angle <= 45.0, "{angle}");
    }

    /// `RaycastAllSegment` 0x0082E420: a segment whose squared length is 1e-6 (0x00B26DD8) or less is not cast
    /// (0x0082E4BD-0x0082E4C4) and meets nothing, even across a box's face; one just longer meets the box.
    #[test]
    fn raycast_all_segment_casts_no_segment_of_squared_length_1e_6_or_less() {
        let g = boxes_at(&[(OWNER, [0.0; 3])]);
        let face = HALF_EXTENT;
        // 0.0008 m across the face: squared 6.4e-7.
        assert!(
            g.object_ids([face + 0.0004, 0.0, 0.0], [face - 0.0004, 0.0, 0.0], SIGHT_MASK)
                .is_empty()
        );
        assert!(
            g.object_ids([face, 0.0, 0.0], [face, 0.0, 0.0], SIGHT_MASK).is_empty(),
            "no length"
        );
        // 0.002 m across it: squared 4e-6.
        let met = g.object_ids([face + 0.001, 0.0, 0.0], [face - 0.001, 0.0, 0.0], SIGHT_MASK);
        assert_eq!(met.iter().map(|(_, id)| *id).collect::<Vec<_>>(), [OWNER]);
    }

    /// 0x0082E420 casts from the start along the unit direction (0x004D47E0 by the length) as far as the length (pushed
    /// at 0x0082E5BA): a box between the ends is met at its distance from the start, one beyond the end is not, and a
    /// segment stopping short of a box meets nothing.
    #[test]
    fn raycast_all_segment_meets_what_lies_between_its_ends_and_nothing_beyond() {
        let g = boxes_at(&[(1, [0.0; 3]), (2, [5.0, 0.0, 0.0])]);
        let met = g.object_ids([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0], SIGHT_MASK);
        assert_eq!(met.len(), 1, "{met:?}");
        assert_eq!(met[0].1, 1);
        assert!((met[0].0 - (3.0 - HALF_EXTENT)).abs() < 1e-3, "met at {}", met[0].0);
        assert!(
            g.object_ids([-3.0, 0.0, 0.0], [-1.0, 0.0, 0.0], SIGHT_MASK).is_empty(),
            "short of the box"
        );
        let both = g.object_ids([-3.0, 0.0, 0.0], [8.0, 0.0, 0.0], SIGHT_MASK);
        let mut ids: Vec<u32> = both.iter().map(|(_, id)| *id).collect();
        ids.sort_unstable();
        assert_eq!(ids, [1, 2], "a longer segment reaches the second");
    }

    /// 0x0082E594: the mask is the groups filter of the scene's raycast (0x0082E5CE): a placeable's box on the segment
    /// is met under a mask holding its group, and not under one without it.
    #[test]
    fn raycast_all_segment_meets_only_shapes_in_the_mask() {
        let g = boxes_at(&[(OWNER, [0.0; 3])]);
        let (from, to) = ([-3.0, 0.0, 0.0], [3.0, 0.0, 0.0]);
        assert_eq!(g.object_ids(from, to, PLACEABLES_GROUP).len(), 1);
        assert!(g.object_ids(from, to, SIGHT_MASK & !PLACEABLES_GROUP).is_empty());
    }

    /// Fixture: how far along x a walk test's line runs to either side of the origin.
    const WALK_REACH: f32 = 5.0;

    /// The walk line along x from -`WALK_REACH` to `WALK_REACH` at z 0, with no side lines and no clearance, in a scene
    /// of one box centred at `at`.
    fn walks_past(at: [f32; 3]) -> bool {
        let g = boxes_at(&[(OWNER, at)]);
        g.walk_line(
            Vec3::new(-WALK_REACH, 0.0, 0.0),
            Vec3::new(WALK_REACH, 0.0, 0.0),
            0.0,
            WALK_SEGMENT_LIFT,
            0.0,
        )
    }

    /// `CCArea::RaycastAllSegmentWalk` 0x006851D0: a shape the segment meets answers 0 (0x006853E2), and the walk line
    /// fails. The box straddles the line's height, which is the walk's lift of 0.5 over z 0.
    #[test]
    fn raycast_all_segment_walk_answers_0_on_any_hit() {
        assert!(!walks_past([0.0, 0.0, HALF_EXTENT]));
    }

    /// 0x0068540A: a segment that meets nothing answers 1. In an empty scene, and beside a box, the line is clear.
    #[test]
    fn raycast_all_segment_walk_answers_1_with_no_hit() {
        let g = scene(&[]);
        assert!(g.walk_line(
            Vec3::new(-WALK_REACH, 0.0, 0.0),
            Vec3::new(WALK_REACH, 0.0, 0.0),
            0.0,
            WALK_SEGMENT_LIFT,
            0.0
        ));
        assert!(walks_past([0.0, 4.0 * HALF_EXTENT, HALF_EXTENT]), "beside the box");
    }

    /// 0x00685247: the cast's mask is 0x24, so a placeable's box (group 0x4) blocks the walk line, as the level's
    /// statics do.
    #[test]
    fn raycast_all_segment_walk_casts_under_mask_0x24() {
        assert_eq!(SIGHT_MASK, 0x24);
        assert_ne!(SIGHT_MASK & PLACEABLES_GROUP, 0);
        assert!(!walks_past([0.0, 0.0, HALF_EXTENT]));
    }

    /// 0x0068525A casts between the two ends alone: a box past `to` or before `from` along the line is not met, and a
    /// segment of no length (from = to, too short to cast, 0x0082E4BD) meets nothing, even inside a box.
    #[test]
    fn raycast_all_segment_walk_meets_only_what_lies_between_the_ends() {
        let beyond = WALK_REACH + 3.0 * HALF_EXTENT;
        assert!(walks_past([beyond, 0.0, HALF_EXTENT]), "past the end");
        assert!(walks_past([-beyond, 0.0, HALF_EXTENT]), "before the start");
        let g = boxes_at(&[(OWNER, [0.0, 0.0, HALF_EXTENT])]);
        assert!(
            g.walk_line(Vec3::ZERO, Vec3::ZERO, 0.0, WALK_SEGMENT_LIFT, 0.0),
            "no length"
        );
    }

    /// The centre walk line (no side lines) along x from (-`WALK_REACH`, 0, 0) to (`WALK_REACH`, 0, 0) with
    /// `clearance`, in a scene of the placeable boxes centred at `floors` (ground: walkable) and thin posts at x = 0, y
    /// = 0 whose feet stand at each z of `posts` (trees: Nonwalkable, never ground, but met by the walk's mask 0x24).
    fn walks_over(floors: &[[f32; 3]], posts: &[f32], clearance: f32) -> bool {
        let g = boxes_at(&floors.iter().map(|&at| (OWNER, at)).collect::<Vec<_>>());
        for &z in posts {
            add_post(&g, [0.0, 0.0, z]);
        }
        g.walk_line(
            Vec3::new(-WALK_REACH, 0.0, 0.0),
            Vec3::new(WALK_REACH, 0.0, 0.0),
            0.0,
            WALK_SEGMENT_LIFT,
            clearance,
        )
    }

    /// 0x006857F4..0x0068580E: the segment starts at the start raised by the lift. With no ground under the end the
    /// line is flat at z 0 + lift: a post reaching just over that height, or standing just under it, blocks it; one
    /// ending just below it, or starting just above, does not.
    #[test]
    fn walk_segment_raises_the_start_by_the_lift() {
        let h = WALK_SEGMENT_LIFT;
        assert!(
            !walks_over(&[], &[h + 0.05 - 2.0 * POST_HALF], 0.0),
            "top just above the lift"
        );
        assert!(
            walks_over(&[], &[h - 0.05 - 2.0 * POST_HALF], 0.0),
            "top just below the lift"
        );
        assert!(!walks_over(&[], &[h - 0.05], 0.0), "foot just below the lift");
        assert!(walks_over(&[], &[h + 0.05], 0.0), "foot just above the lift");
    }

    /// 0x00685821..0x0068583A: where GroundHeight meets nothing under the end, the end is the end's own z plus the
    /// lift, not the probe's raised z (end z + 1.0) plus the lift: the line's middle is at 0.5, not 1.0, so a post
    /// whose foot is at 0.6 is passed.
    #[test]
    fn walk_segment_ends_at_its_own_z_where_no_ground_is_met() {
        let mid_if_probe_z = (WALK_SEGMENT_LIFT + 2.0 * WALK_SEGMENT_LIFT + WALK_SEGMENT_LIFT) / 2.0;
        assert!(walks_over(&[], &[0.6], 10.0));
        assert!(mid_if_probe_z > 0.6, "the probe's z would have met the post");
        assert!(!walks_over(&[], &[0.4], 10.0), "the line at 0.5 meets a post from 0.4");
    }

    /// 0x00685812..0x0068583A: the end is GroundHeight under it plus the lift. A floor whose top is at -2 under the end
    /// brings the end down to -1.5, the line's middle to -0.5: a post from -2.45 to -0.45 blocks it, one ending at -0.6
    /// does not. A lower end is not raised by the clearance cap, even a clearance of 0.
    #[test]
    fn walk_segment_ends_on_the_ground_under_its_end() {
        let floor = [WALK_REACH, 0.0, -2.0 - HALF_EXTENT];
        assert!(
            !walks_over(&[floor], &[-0.45 - 2.0 * POST_HALF], 0.0),
            "the lowered line meets it"
        );
        assert!(
            walks_over(&[floor], &[-0.6 - 2.0 * POST_HALF], 0.0),
            "passes over a post below its middle"
        );
        assert!(
            walks_over(&[], &[-0.45 - 2.0 * POST_HALF], 0.0),
            "the flat line, no floor, passes over it"
        );
    }

    /// GroundHeight is asked from the end's z raised by twice the lift (0x00685812: lift + lift added to to.z), and its
    /// first ray starts 3 m over that: a floor whose top is 3.7 m over the end is under the ray's start (4 m) and is
    /// met, so the end climbs onto it. The climb is clear of the cap with clearance 10, and the line rises through a
    /// post standing at its middle's height.
    #[test]
    fn walk_segment_asks_the_ground_twice_the_lift_over_its_end() {
        let floor = [WALK_REACH, 0.0, 3.7 - HALF_EXTENT];
        // End 3.7 + 0.5 = 4.2; start 0.5; middle 2.35.
        assert!(
            !walks_over(&[floor], &[2.2], 10.0),
            "the climbing line meets a post from 2.2"
        );
        assert!(walks_over(&[], &[2.2], 10.0), "with no floor the line stays at 0.5");
    }

    /// 0x0068584D..0x00685871: an end over the start by more than the clearance is brought down to the start's z plus
    /// the clearance. A floor topped at 2 under the end puts the end at 2.5, 2 over the start's 0.5: with clearance 10
    /// the line's middle is at 1.5 and meets a post from 1.45; with clearance 1.75 the end is 2.25, the middle 1.375,
    /// and the line passes under that post but meets one ending at 1.45.
    #[test]
    fn walk_segment_caps_a_climb_at_the_clearance() {
        let floor = [WALK_REACH, 0.0, 2.0 - HALF_EXTENT];
        assert!(!walks_over(&[floor], &[1.45], 10.0), "uncapped: the middle is 1.5");
        assert!(walks_over(&[floor], &[1.45], 1.75), "capped: the middle is 1.375");
        assert!(
            !walks_over(&[floor], &[1.45 - 2.0 * POST_HALF], 1.75),
            "capped: meets a post under 1.45"
        );
        assert!(
            walks_over(&[floor], &[1.45 - 2.0 * POST_HALF], 10.0),
            "uncapped: passes over it"
        );
    }

    /// `PhysicsObject::CreateTriggerShapes` 0x00839140: every actor of the object (the array at +0xC..+0x10, the loop
    /// 0x00839160..0x00839193) has its trigger twins made, the second actor's box as much as the first's.
    #[test]
    fn physics_object_create_trigger_shapes_gives_every_actor_its_triggers() {
        let boxes = [[0.0, 0.0, 0.0], [0.0, 5.0, 0.0]];
        let x = HALF_EXTENT + CAPSULE.radius + 0.1;
        assert_eq!(triggers_met(&boxes, [x, 0.0, 0.0]), [(OWNER, 0)].into());
        assert_eq!(triggers_met(&boxes, [x, 5.0, 0.0]), [(OWNER, 1)].into());
        let three = [[0.0, 0.0, 0.0], [0.0, 5.0, 0.0], [0.0, 10.0, 0.0]];
        assert_eq!(triggers_met(&three, [x, 10.0, 0.0]), [(OWNER, 2)].into());
    }

    /// 0x00839140: each actor is given the one margin its caller passed (pushed again for every call, 0x0083917F), the
    /// 0.2 of `CCPlaceable::AddToScene` (0x0074F7A0): a creature just past a box but inside the grown box meets it, one
    /// past the grown box does not, for the second actor as for the first.
    #[test]
    fn physics_object_create_trigger_shapes_grows_every_actors_boxes_by_the_margin() {
        let boxes = [[0.0, 0.0, 0.0], [0.0, 5.0, 0.0]];
        let touch = HALF_EXTENT + CAPSULE.radius;
        for (y, shape) in [(0.0, 0), (5.0, 1)] {
            assert_eq!(
                triggers_met(&boxes, [touch + TRIGGER_MARGIN - 0.05, y, 0.0]),
                [(OWNER, shape)].into(),
                "inside the grown box of actor {shape}"
            );
            assert!(
                triggers_met(&boxes, [touch + TRIGGER_MARGIN + 0.05, y, 0.0]).is_empty(),
                "past the grown box of actor {shape}"
            );
        }
    }

    /// `CCPlaceable::AddToScene` (0x0074F7A0) makes the trigger twins only where the placeable_types row's
    /// EnableCollisionEvent is not 0 (the JZ at 0x0074F82E skips CALL 0x0074F841): a creature inside the grown box of a
    /// placeable without the event meets no trigger, and meets it with the event.
    #[test]
    fn add_to_scene_0x0074f7a0_makes_trigger_twins_only_with_the_collision_event() {
        let g = boxes_at(&[(OWNER, [0.0; 3])]);
        let feet = [HALF_EXTENT + CAPSULE.radius + 0.1, 0.0, 0.0];
        let twins = |wanted: &dyn Fn(u32) -> bool| g.box_overlaps(CAPSULE, feet, TRIGGER_MARGIN, wanted);
        assert!(twins(&|_| false).is_empty());
        assert_eq!(twins(&|owner| owner == OWNER), [(OWNER, 0)].into());
    }

    /// 0x00839140: an object with no actor (the count 0 at 0x0083914C, or an empty array) makes no trigger: the
    /// placeable has no shapes and a creature where a box would be meets nothing.
    #[test]
    fn physics_object_create_trigger_shapes_of_no_actors_makes_no_trigger() {
        let g = scene(&[]);
        assert!(
            g.add_placeable(
                OWNER,
                &phy_of_actors(&[]),
                &[],
                [0.0; 3],
                [0.0, 0.0, 0.0, 1.0],
                true,
                false
            )
            .is_none()
        );
        assert!(g.box_overlaps(CAPSULE, [0.0; 3], 0.0, &|_| true).is_empty());
    }

    /// `CCPlaceable::SetCollisionBlocking` (0x0074D350) -> `PhysicsObject::SetGroupsMask` (0x008398A0) ->
    /// `PhysicsActor::SetGroupsMask` (0x0081E5F0) writes its mask over every shape of the placeable's NxActors, the 0.2
    /// m trigger twins of `CreateTriggerShapes` (0x00820120) among them, and the report's halves both need the
    /// Placeables bit (0x007E96B0: `c & 4`, `flags & 4`): a door that blocks is met by its twins and its boxes, an open
    /// one (Items alone) and a removed dead placeable by neither, a placeable out of the scene by neither, and one over
    /// which nothing is written by each box's own mask.
    #[test]
    fn set_collision_blocking_0x0074d350_writes_the_twins_mask_too() {
        let g = scene(&[]);
        let phy = phy_of_actors(&[[0.0; 3]]);
        let prop = add(&g, OWNER, &phy, &[], [0.0; 3], false);
        let in_twin = [HALF_EXTENT + CAPSULE.radius + 0.1, 0.0, 0.0];
        let in_box = [HALF_EXTENT + CAPSULE.radius - 0.1, 0.0, 0.0];
        let met = |g: &Ground| {
            (
                !g.box_overlaps(CAPSULE, in_twin, TRIGGER_MARGIN, &|_| true).is_empty(),
                !g.box_overlaps(CAPSULE, in_box, 0.0, &|_| true).is_empty(),
            )
        };
        assert_eq!(met(&g), (true, true), "as made, each shape its own");
        let model = (phy.clone(), Vec::new());
        #[rustfmt::skip]
        let steps = [(Shapes::Door { blocks: true }, (true, true)), (Shapes::Door { blocks: false }, (false, false)), (Shapes::Door { blocks: true }, (true, true)), (Shapes::Dead, (false, false)), (Shapes::Own, (true, true)), (Shapes::Off, (false, false))];
        for (shapes, wanted) in steps {
            g.apply_shapes(prop, shapes, Some(&model));
            assert_eq!(met(&g), wanted, "{shapes:?}");
        }
    }

    /// 0x0074D350 writes a blocking door's own mask, its physics object's (+0x6D8, the OR of an actor's shapes'), over
    /// every shape: a box of the door whose own mask lacks the Placeables bit has a twin that triggers while the door
    /// blocks, and none while each shape keeps its own.
    #[test]
    fn a_blocking_doors_mask_gives_every_box_the_placeables_bit() {
        let g = scene(&[]);
        let phy = phy_of_shapes(&[(PHY_BOX, [0.0; 3], true), (PHY_BOX, [0.0, 5.0, 0.0], false)]);
        let prop = add(&g, OWNER, &phy, &[], [0.0; 3], false);
        let at_second = [HALF_EXTENT + CAPSULE.radius + 0.1, 5.0, 0.0];
        assert!(g.box_overlaps(CAPSULE, at_second, TRIGGER_MARGIN, &|_| true).is_empty());
        g.apply_shapes(prop, Shapes::Door { blocks: true }, Some(&(phy, Vec::new())));
        assert_eq!(
            g.box_overlaps(CAPSULE, at_second, TRIGGER_MARGIN, &|_| true),
            [(OWNER, 1)].into()
        );
    }

    /// A box's actor is posed by its `.mmh` node's place in the model, its parents' turns and translations composed
    /// from the top down (DAOLib's `ShapesOf` with the model): a child a metre along its parent's x, under a parent
    /// turned a right angle about z and standing at (0, 0, 2), is at (0, 1, 2); a name the model lacks leaves the box
    /// where the `.phy` puts it.
    #[test]
    fn a_boxs_node_frame_composes_its_parents_from_the_top() {
        use paragon_formats::model::{Hierarchy, Node};
        let model = Hierarchy {
            nodes: vec![
                Node {
                    name: "Top".into(),
                    translation: [0.0, 0.0, 2.0],
                    rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array(),
                    ..Node::default()
                },
                Node {
                    name: "Leaf".into(),
                    parent: Some(0),
                    translation: [1.0, 0.0, 0.0],
                    ..Node::default()
                },
            ],
            ..Hierarchy::default()
        };
        let at = node_frame(&model, "Leaf").transform_point3(Vec3::ZERO);
        assert!(at.distance(Vec3::new(0.0, 1.0, 2.0)) < 1e-5, "{at}");
        assert_eq!(node_frame(&model, "Nowhere"), Affine3A::IDENTITY);
    }

    /// #256's exit (`plc_invisowide_01_0`, one box of 0x81000004, met level with its middle 1.7 m up at its place): a
    /// creature standing in it is met by its trigger twin and its box while the box keeps its own mask or a blocking
    /// door's, and by neither as an open door's (Items) or out of the scene, as `SetGroupsMask` (0x0081E5F0) leaves the
    /// twin's mask.
    #[test]
    fn an_open_exits_twin_springs_nothing() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let model = model_shapes(&install, "plc_invisowide_01_0").expect("the exit's shapes");
        let g = scene(&[]);
        let prop = add(&g, 7, &model.0, &model.1, [10.0, 0.0, 0.0], true);
        let feet = [10.0, 0.0, 1.7 - CAPSULE.above];
        let met = |g: &Ground| {
            [TRIGGER_MARGIN, 0.0].map(|margin| g.box_overlaps(CAPSULE, feet, margin, &|_| true) == [(7, 0)].into())
        };
        assert_eq!(met(&g), [true; 2], "its own mask has the Placeables bit");
        for (shapes, wanted) in [
            (Shapes::Door { blocks: true }, true),
            (Shapes::Door { blocks: false }, false),
            (Shapes::Off, false),
        ] {
            g.apply_shapes(prop, shapes, Some(&model));
            assert_eq!(met(&g), [wanted; 2], "{shapes:?}");
        }
    }

    /// `MakeTriggerBoxShapeDesc` (0x0081C9B0) gives no descriptor for a shape that is not a box (0x0081C9D4), so
    /// `CreateTriggerShapes` (0x008201F7) makes no twin of a sphere, and the box after it still gets its own, numbered
    /// among the boxes.
    #[test]
    fn create_trigger_shapes_0x00820120_makes_no_twin_of_a_sphere() {
        let g = scene(&[]);
        let phy = phy_of_shapes(&[(PHY_SPHERE, [0.0; 3], true), (PHY_BOX, [10.0, 0.0, 0.0], true)]);
        add(&g, OWNER, &phy, &[], [0.0; 3], false);
        assert!(g.box_overlaps(CAPSULE, [0.0; 3], TRIGGER_MARGIN, &|_| true).is_empty());
        assert_eq!(
            g.box_overlaps(CAPSULE, [10.0, 0.0, 0.0], TRIGGER_MARGIN, &|_| true),
            [(OWNER, 0)].into()
        );
    }

    /// `MakeTriggerBoxShapeDesc` copies the box's local pose (0x0081CB11-0x0081CB30) and `CreateTriggerShapes` makes
    /// the twin in the box's own actor (0x00820263-0x0082026D): the placeable's place and turn carry it, its box 5 m
    /// along the model's x standing 5 m along y under a quarter turn about z, and nowhere the model alone would put it;
    /// a second placeable's twin is its own (`SetShapeOwner` 0x0081C880 from the box's, 0x00820289).
    #[test]
    fn create_trigger_shapes_0x00820120_puts_the_twin_at_its_box_in_the_placeable() {
        let g = scene(&[]);
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();
        g.add_placeable(
            OWNER,
            &phy_of_actors(&[[5.0, 0.0, 0.0]]),
            &[],
            [0.0, 0.0, 3.0],
            quarter,
            true,
            false,
        )
        .expect("a prop");
        add(&g, OWNER + 1, &phy_of_actors(&[[0.0; 3]]), &[], [20.0, 0.0, 0.0], false);
        let met = |feet: [f32; 3]| g.box_overlaps(CAPSULE, feet, TRIGGER_MARGIN, &|_| true);
        let above = |x: f32, y: f32, z: f32| [x, y, z - CAPSULE.above];
        assert_eq!(met(above(0.0, 5.0, 3.0)), [(OWNER, 0)].into());
        assert!(
            met(above(5.0, 0.0, 3.0)).is_empty(),
            "not where the model alone puts it"
        );
        assert!(met(above(0.0, 5.0, 0.0)).is_empty(), "nor below the placeable's place");
        assert_eq!(met(above(20.0, 0.0, 0.0)), [(OWNER + 1, 0)].into());
    }
}
