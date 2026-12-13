//! Scene loading, active-scene access, and static actors.

use super::placeables::Prop;
use super::rooms::{RoomLists, room_visibility};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::{Collision, Index, TreeActor};
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::rooms::RoomMasks;
use std::sync::{Arc, Mutex, RwLock};

pub struct GroundScene {
    pub(super) collision: RwLock<Collision>,
    /// Whether the level's static physics was put in (`PhysicsScene::IsStaticPhysicsLoaded` 0x0082D7E0, the scene's
    /// +0x18B, which `PhysicsScene::LoadStaticPhysics` 0x0082B990 sets at 0x0082BB6D once the collection is
    /// instantiated and nothing clears): so for the level's scene, not for the scene of the placeables alone.
    pub(super) static_physics: bool,
    /// A chunked (terrain) area: GroundHeight's ray is mask 0x24, else 0x02000000 (above).
    pub(super) chunked: bool,
    /// Each room's number and the numbers of the rooms it sees (its `.rml`'s EnvRoomVisibilityList), for the rooms
    /// whose `.rml` was read.
    pub(super) sees: HashMap<i32, Vec<i32>>,
    /// The rooms (or a chunked area's chunks) the area's load made from the layout's room list, each with its masks as
    /// built once they are all made ([`paragon_core::world::rooms::build_room_masks`]): the list `RoomAt` finds a room
    /// in (`GetRoomById` 0x005CFAF0). `IAreaLayout::Load` (0x005D1290) maps each element's place in the `.arl`'s list
    /// (field 0xBC8) to its room number (0xBD7) in the map at +0x448 (0x005D1899), and the load makes room `key` with
    /// the number that map holds for `key` (`GetRoomIdOfCell` 0x005D0E20, then `NewRoom` 0x005C8D10).
    pub(super) room_masks: std::collections::HashMap<i32, RoomMasks>,
    /// Each room's EnvRoomConnectivityList, for the rooms that have one (rooms.rs).
    pub(super) connects: HashMap<i32, Vec<i32>>,
    /// Last room by object ID, keyed by the effective probe position including object height.
    pub(super) rooms: Mutex<HashMap<u32, (CoreVec3, i32)>>,
    /// The install, for the tables an object's `GetHeight` reads (its room's ray, [`Ground::room_of`]); none in a test.
    pub(super) install: Option<Arc<Index>>,
    /// Each placeable in the scene by its prop: its owner, and what its actors hold for the trigger report ([`Prop`]).
    pub(super) props: Mutex<HashMap<u32, Prop>>,
}

/// The level's collision scene.
#[derive(Resource, Clone)]
pub struct Ground(pub Arc<GroundScene>);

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
    CURRENT.read().ok()?.as_ref()?.walk().cloned()
}

/// Clears [`current`], dropping the active scene on area teardown so a torn-down area's collision scene does not stay
/// pinned globally.
pub(crate) fn clear_current() {
    if let Ok(mut current) = CURRENT.write() {
        *current = None;
    }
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
impl Ground {
    /// The scene of a level: its static physics (its `.opf`, or its `.arl`'s) where it has readable shapes, else none
    /// (`LoadEnvStatPhys` 0x00822B10 returns early at 0x00822B4E and 0x00822B79), the placeables' shapes put in after
    /// ([`super::placeable_shapes`]). Replaces [`current`].
    pub fn read(install: &Arc<Index>, level: &str) -> Self {
        Self::read_with_collision(install, level, !std::env::var_os("PARAGON_NO_GROUND").is_some())
    }

    /// Pure CPU/IO build of a level's static physics and room visibility graph without publishing it as [`current`].
    /// Safe to run off the main thread during `BackgroundPrep`; call [`Self::activate`] on the main thread when the
    /// scene takes over.
    pub(crate) fn prepare_with_collision(install: &Arc<Index>, level: &str, collision_enabled: bool) -> Self {
        Self::scene_with_collision_arl(install, level, collision_enabled, None, None)
    }

    /// Same as [`Self::prepare_with_collision`], reusing already-read `<level>.arl` bytes and optionally its already
    /// parsed `EnvStatPhysData` collision bytes so `.arl` is not read or parsed twice.
    pub(crate) fn prepare_with_collision_arl(
        install: &Arc<Index>,
        level: &str,
        collision_enabled: bool,
        arl_bytes: Option<&[u8]>,
        arl_collision: Option<&[u8]>,
    ) -> Self {
        Self::scene_with_collision_arl(install, level, collision_enabled, arl_bytes, arl_collision)
    }

    /// Publishes this scene as [`current`].
    pub(crate) fn activate(&self) {
        if let Ok(mut current) = CURRENT.write() {
            *current = Some(self.clone());
        }
    }

    pub(crate) fn read_with_collision(install: &Arc<Index>, level: &str, collision_enabled: bool) -> Self {
        let ground = Self::prepare_with_collision(install, level, collision_enabled);
        ground.activate();
        ground
    }

    /// Whether this is another scene than the one `seen` held (none at first), `seen` holding this one after: a
    /// system that keeps what it put in a scene (its placeables' props, the poses it sent) starts over in a new scene,
    /// a level's read again ([`Ground::read`]), and not in the same one marked changed, whose props stay in it (#580: a
    /// scope over the resource re-inserted it, every placeable was put in again as a prop of its own, and a door opened
    /// after kept its shut copy across the doorway).
    pub(crate) fn replaces(&self, seen: &mut std::sync::Weak<GroundScene>) -> bool {
        let new = seen.as_ptr() != Arc::as_ptr(&self.0);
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

    #[cfg(test)]
    pub(super) fn scene(install: &Arc<Index>, level: &str) -> Self {
        Self::scene_with_collision_arl(
            install,
            level,
            std::env::var_os("PARAGON_NO_GROUND").is_none(),
            None,
            None,
        )
    }

    fn scene_with_collision_arl(
        install: &Arc<Index>,
        level: &str,
        collision_enabled: bool,
        arl_bytes: Option<&[u8]>,
        arl_collision: Option<&[u8]>,
    ) -> Self {
        let _phase = paragon_assets::profile::phase("Ground::read");
        // The .opf's XML where there is one, else the .arl's EnvStatPhysData, the same collection in
        // NXU's binary form (core reads both into the same shapes, DAOLib #197).
        let owned_arl;
        let arl = if let Some(bytes) = arl_bytes {
            Some(bytes)
        } else {
            owned_arl = install.read(&format!("{level}.arl")).ok();
            owned_arl.as_deref()
        };
        let physics = install
            .read(&format!("{level}.opf"))
            .map_err(|e| e.to_string())
            .or_else(|_| {
                if let Some(c) = arl_collision {
                    if c.is_empty() {
                        Err("no static physics in its .opf or .arl".to_string())
                    } else {
                        Ok(c.to_vec())
                    }
                } else {
                    arl.ok_or_else(|| format!("missing {level}.arl"))
                        .and_then(|bytes| paragon_assets::Grid::parse(bytes).map_err(|e| e.to_string()))
                        .map(|grid| grid.collision)
                        .and_then(|c| {
                            if c.is_empty() {
                                Err("no static physics in its .opf or .arl".to_string())
                            } else {
                                Ok(c)
                            }
                        })
                }
            });
        let ground = physics.and_then(|bytes| {
            if !collision_enabled {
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
        let layout = arl.and_then(|bytes| paragon_assets::LevelLayout::parse(bytes).ok());
        let (sees, connects) = layout.as_ref().map_or_default(|l| room_visibility(install, l));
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
    pub(super) fn of(
        collision: Collision,
        static_physics: bool,
        chunked: bool,
        list: &[i32],
        (sees, connects): RoomLists,
        install: Option<Arc<Index>>,
    ) -> Self {
        let room_masks =
            paragon_core::world::rooms::build_room_masks(list, |room| sees.get(&room).map(Vec::as_slice), chunked);
        Self(Arc::new(GroundScene {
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

    /// An empty scene marked as having static physics loaded so `Ground::walk` returns `Some(self)` in tests.
    #[cfg(test)]
    pub(crate) fn empty_static() -> Self {
        Self::of(Collision::new(), true, false, &[], RoomLists::default(), None)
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
}
