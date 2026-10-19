//! The level's collision (issue #72): its static shapes and its placeables', as a scene a ray is cast
//! through (daolib-sys's `Collision`, core's `collision::StaticPhysicsOf` and `ShapesOf` over its
//! triangle tree), and what the engine asks of it.
//!
//! - **GroundHeight** (0x00685430, lib-agent-2's reading, DAOLib dev/PATHFINDING.md and the listing
//!   read for this): a ray down from z + 3.0 m over 100 m, the input z kept on a miss. The ray's mask
//!   is read in the listing, not named in the notes: where the area's chunk manager answers
//!   0x0067B4D0 true it is 0x24 (placeables and static geometry), and a hit that is not Nonwalkable
//!   (0x01000000) is the ground; a hit that is, or a miss, takes every hit of the same ray (slot
//!   0x20) and the one not Nonwalkable whose z is nearest the input z. Where it answers false the
//!   mask is 0x02000000 (Walkable) and the nearest hit is the ground. 0x0067B4D0 tests the level
//!   layout's ChunkManager +0x7C, the `.arl`'s EnvAreaChunkIsChunk (3122), stored by the layout's
//!   load 0x005D1290 (lib-agent-2): a chunked (terrain) area such as the Wilds, whose ground is
//!   static geometry not marked Walkable (0x80002020), takes 0x24; an interior, whose floors are
//!   Walkable, 0x02000000.
//! - **A walking creature's z** (0x006B6880 and 0x006B2220, lib-agent-2's reading, %TEMP%
//!   lib-agent-2-ground-walk.md): a PhysX capsule controller moved by (the step's xy, -9.81) with
//!   mask 0x2011134, stepOffset 0.5, skin 0.1, and z = the capsule's centre minus its offset, exactly,
//!   each frame; the grid's height is never z. [`Ground::walk_height`] is the stand-in: a ray down
//!   from the creature's z + 0.5 (the step) over the 9.81 m fall, mask 0x2011134, its first hit the
//!   floor. It is a ray at the creature's centre, not a capsule sweep: the capsule's radius
//!   (max(0.6 r, 0.1)) and the slope limit (cos 60 degrees) are not applied, so a creature at an
//!   edge or on a slope steeper than 60 degrees differs. Where nothing is met the z is kept (the
//!   airborne case keeps z too).
//! - **The eye-to-eye ray** (0x0067C530, DAOLib dev/COLLISION.md): mask 0x24, z + 1.8 at both ends.
//! - **A creature's room** (0x00695D70 over ChunkManager slot 2, 0x005D1E00, DAOLib dev/COLLISION.md
//!   section 3): a ray from (x, y, z + 2.0) straight down, unbounded, mask 0x20 (static geometry), the
//!   first hit whose actor has a room id; the id is the actor record's EnvRoomID, the same numbering
//!   as the layout's room list and each `.rml`'s EnvRoomVisibilityList. [`Ground::room_of`] casts it
//!   once for a creature and keeps it while the creature stands still. INFERRED: the order hits are
//!   taken in (nearest first here; the engine's report order is not read), the offset slot 0x1B0(0)
//!   added to z (taken as 0), and the hit's flags bit 2 that the engine also skips (not read).
//! - **The area query's room test** (0x00685B50, lib-agent-2's reading): [`Ground::views`], a
//!   newcomer in the perceiver's room or in one its room sees; a perceiver in no room sees no one.
//! - **A placeable's shapes** from its model's `.phy` placed by its place and facing; a door's are
//!   off while its state does not block (0x0074D350), the others always on.
//!
//! The level's shapes are its `.opf`'s, or where it has none (the Wilds, ost100d, the add-ins'
//! levels) the `.arl`'s EnvStatPhysData, the same collection in NXU's binary form, which core reads
//! into the same shapes (DAOLib #197, checked equal on the 132 levels with both). Eight levels have
//! neither (brc201d, combat2, den510c, lak519d, orz703d and three test levels): no ground scene, and
//! the walk grid's height stays.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use daolib_sys::{Collision, Index};
use std::sync::{Arc, Mutex, RwLock};

/// The mask of the eye-to-eye ray: placeables and static geometry.
pub const SIGHT_MASK: u32 = 0x24;
const WALKABLE: u32 = 0x0200_0000;
const NONWALKABLE: u32 = 0x0100_0000;
/// GroundHeight's ray starts this far above the input z and goes this far down.
const LIFT: f32 = 3.0;
const REACH: f32 = 100.0;
/// The mask of the creature's capsule controller's moves.
const WALK_MASK: u32 = 0x0201_1134;
const STEP_OFFSET: f32 = 0.5;
const FALL: f32 = 9.81;

pub struct GroundScene {
    collision: RwLock<Collision>,
    /// A chunked (terrain) area: GroundHeight's ray is mask 0x24, else 0x02000000 (above).
    chunked: bool,
    /// Each room's number and the numbers of the rooms it sees (its `.rml`'s EnvRoomVisibilityList); empty where
    /// the layout could not be read, and then the room test passes everyone.
    sees: HashMap<i32, Vec<i32>>,
    /// A creature's room as last cast, with the position it was cast at.
    rooms: Mutex<HashMap<u32, ([f32; 3], Option<i32>)>>,
}

/// The level's collision scene.
#[derive(Resource, Clone)]
pub struct Ground(pub Arc<GroundScene>);

/// The scene of the area shown, for the script host (a `Data` is made in many places).
static CURRENT: RwLock<Option<Ground>> = RwLock::new(None);

/// The scene of the area shown, where it has one.
pub fn current() -> Option<Ground> {
    CURRENT.read().ok().and_then(|g| g.clone())
}

impl Ground {
    /// The scene of a level (its `.opf`, or its `.arl`'s static physics); none where it has no readable shapes. Replaces
    /// [`current`] either way.
    pub fn read(install: &Index, level: &str) -> Option<Self> {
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
        let ground = match ground {
            Ok(collision) => Some(Ground(Arc::new(GroundScene {
                chunked: layout.as_ref().is_some_and(|l| l.chunked),
                collision: RwLock::new(collision),
                sees: layout.as_ref().map(|l| room_visibility(install, l)).unwrap_or_default(),
                rooms: Mutex::default(),
            }))),
            Err(e) => {
                warn!("{level}: no collision: {e}");
                None
            }
        };
        if let Ok(mut current) = CURRENT.write() {
            current.clone_from(&ground);
        }
        ground
    }

    /// The ground under a point: GroundHeight, the input z where nothing is met.
    pub fn height(&self, at: [f32; 3]) -> f32 {
        self.probe(at).map_or(at[2], |h| h.point[2])
    }

    /// GroundHeight's hit (its height and normal), none where nothing is met (the engine's hit flag clear).
    pub fn probe(&self, at: [f32; 3]) -> Option<daolib_sys::Hit> {
        let c = self.0.collision.read().ok()?;
        let top = at[2] + LIFT;
        let (from, to) = ([at[0], at[1], top], [at[0], at[1], top - REACH]);
        if !self.0.chunked {
            return c.cast(from, to, WALKABLE);
        }
        if let Some(hit) = c.cast(from, to, SIGHT_MASK)
            && hit.bits0 & NONWALKABLE == 0
        {
            return Some(hit);
        }
        c.cast_all(from, to, SIGHT_MASK, 32)
            .into_iter()
            .filter(|h| h.bits0 & NONWALKABLE == 0)
            .min_by(|a, b| (a.point[2] - at[2]).abs().total_cmp(&(b.point[2] - at[2]).abs()))
    }

    /// The floor under a walking creature at `at` (see the module): the first hit of a ray from 0.5 m
    /// above its z down 9.81 m + 0.5 m, mask 0x2011134; the z kept on a miss.
    pub fn walk_height(&self, at: [f32; 3]) -> f32 {
        let Ok(c) = self.0.collision.read() else { return at[2] };
        let from = [at[0], at[1], at[2] + STEP_OFFSET];
        let to = [at[0], at[1], at[2] + STEP_OFFSET - FALL - STEP_OFFSET];
        c.cast(from, to, WALK_MASK).map_or(at[2], |h| h.point[2])
    }

    /// Whether the ray between two points meets nothing under the eye-to-eye mask.
    pub fn clear(&self, from: [f32; 3], to: [f32; 3]) -> bool {
        self.0
            .collision
            .read()
            .is_ok_and(|c| c.cast(from, to, SIGHT_MASK).is_none())
    }

    /// The room a creature stands in (see the module), cast once while it stays where it is; none for no room.
    pub fn room_of(&self, world: &paragon_script::World, id: u32) -> Option<i32> {
        let at = world.get(id)?.position;
        let mut kept = self.0.rooms.lock().ok()?;
        if let Some((was, room)) = kept.get(&id)
            && *was == at
        {
            return *room;
        }
        let room = self.0.collision.read().ok()?.room_at(at);
        kept.insert(id, (at, room));
        room
    }

    /// The room test of the area query (0x00685B50): the second creature stands in the first's room or one it
    /// sees; the first in no room sees no one. True where the level has no room list.
    pub fn views(&self, world: &paragon_script::World, a: u32, b: u32) -> bool {
        if self.0.sees.is_empty() {
            return true;
        }
        let Some(from) = self.room_of(world, a) else {
            return false;
        };
        let Some(to) = self.room_of(world, b) else { return false };
        from == to || self.0.sees.get(&from).is_some_and(|s| s.contains(&to))
    }

    /// Whether one creature sees another (0x0067C530): the ray between their eyes, each
    /// [`paragon_script::EYE_HEIGHT`] above its place, is clear.
    pub fn sees(&self, world: &paragon_script::World, a: u32, b: u32) -> bool {
        let (Some(a), Some(b)) = (world.get(a), world.get(b)) else {
            return true;
        };
        let eye = |p: [f32; 3]| [p[0], p[1], p[2] + paragon_script::EYE_HEIGHT];
        self.clear(eye(a.position), eye(b.position))
    }
}

/// Each room's number and the rooms it sees: the layout's room list (`<level>.arl`) gives each room's number and
/// its definition, whose EnvRoomVisibilityList names rooms by those numbers (core's level.h, `Room`).
fn room_visibility(install: &Index, layout: &daolib_sys::LevelLayout) -> HashMap<i32, Vec<i32>> {
    let mut sees = HashMap::default();
    for (id, file) in &layout.rooms {
        if let Ok(room) = install
            .read(&format!("{}.rml", file.to_ascii_lowercase()))
            .and_then(|bytes| daolib_sys::Room::parse(&bytes))
        {
            sees.insert(
                *id,
                room.sees().into_iter().filter_map(|n| i32::try_from(n).ok()).collect(),
            );
        }
    }
    sees
}

/// Each placeable's shapes in the scene, a door's switched by its state. All again where the scene
/// is new (an area entered).
#[allow(clippy::type_complexity)]
pub(crate) fn placeable_shapes(
    install: Res<crate::level::Install>,
    world: Res<crate::scripting::ScriptWorld>,
    ground: Option<Res<Ground>>,
    mut added: Local<HashMap<u32, (u32, bool)>>,
    mut models: Local<HashMap<i32, Option<Arc<Vec<u8>>>>>,
    mut doors: Local<HashMap<i32, bool>>,
) {
    let Some(ground) = ground else { return };
    if ground.is_added() || ground.is_changed() {
        added.clear();
    }
    let hero_area = world.0.get(world.0.hero()).map(|h| h.area);
    for id in world.0.ids() {
        let Some(o) = world.0.get(id) else { continue };
        if o.kind != paragon_script::ObjectType::Placeable || o.appearance <= 0 || Some(o.area) != hero_area {
            continue;
        }
        let state = o.state.get(paragon_script::PLACEABLE_STATE).copied().unwrap_or(0);
        let is_door = *doors.entry(o.appearance).or_insert_with(|| {
            (0..8).any(|s| crate::scripting::placeable_blocks(&install.0, o.appearance, s) == Some(true))
        });
        let on = !is_door || crate::scripting::placeable_blocks(&install.0, o.appearance, state) == Some(true);
        match added.get(&id).copied() {
            Some((_, was)) if was == on => continue,
            Some((prop, _)) => {
                if let Ok(mut c) = ground.0.collision.write() {
                    c.set_prop_enabled(prop, on);
                }
                added.insert(id, (prop, on));
                continue;
            }
            None => {}
        }
        let phy = models
            .entry(o.appearance)
            .or_insert_with(|| {
                let model = install
                    .0
                    .table_cell("placeable_types.gda", o.appearance, "ModelName")
                    .ok()?
                    .text()?
                    .to_ascii_lowercase();
                (!model.is_empty())
                    .then(|| install.0.read(&format!("{model}.phy")).ok())
                    .flatten()
                    .map(Arc::new)
            })
            .clone();
        let Some(phy) = phy else {
            // No shapes: it never blocks (dev/COLLISION.md section 2). Not asked again.
            added.insert(id, (u32::MAX, true));
            continue;
        };
        // Its facing about z, as GetFacing has it (0 along +y).
        let half = o.facing.to_radians() * 0.5;
        let turn = [0.0, 0.0, half.sin(), half.cos()];
        let Ok(mut c) = ground.0.collision.write() else {
            continue;
        };
        match c.add_prop(&phy, o.position, turn) {
            Some(prop) => {
                c.set_prop_enabled(prop, on);
                added.insert(id, (prop, on));
            }
            None => _ = added.insert(id, (u32::MAX, true)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_script::{ObjectType, World};

    fn scene(sees: &[(i32, &[i32])]) -> Ground {
        Ground(Arc::new(GroundScene {
            collision: RwLock::new(Collision::new()),
            chunked: true,
            sees: sees.iter().map(|(r, s)| (*r, s.to_vec())).collect(),
            rooms: Mutex::default(),
        }))
    }

    fn two() -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let a = w.add(ObjectType::Creature, "a", "a", area, [0.0; 3]);
        let b = w.add(ObjectType::Creature, "b", "b", area, [5.0, 0.0, 0.0]);
        (w, a, b)
    }

    #[test]
    fn no_room_list_passes_everyone() {
        let (w, a, b) = two();
        assert!(scene(&[]).views(&w, a, b));
    }

    #[test]
    fn a_perceiver_in_no_room_sees_no_one() {
        // An empty scene puts no creature in a room.
        let (w, a, b) = two();
        assert!(!scene(&[(1101, &[1102])]).views(&w, a, b));
    }
}
