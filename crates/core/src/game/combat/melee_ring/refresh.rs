use super::geometry::{PLACES, SLOPE_DEGREES, place_middle, ring_vertex};
use super::{MeleeRings, Ring, ring_facing, rings_of_mut, update_melee_ring_centre};
use crate::game::combat::attack::reach;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

#[cfg(test)]
use super::build_if_never_built;
#[cfg(test)]
use crate::{game::combat::CreatureData, world::state::object_table::ObjectId};

/// The host's walk grid as `RefreshMeleeRing` (`0x006AC510`) asks it for a ring's walls: `ring_clear(centre, radius)`
/// is `0x00A46FC0(area, centre, radius, 0, 0)` (no cell of kind 7 or 8 and up about the centre: the whole ring is
/// open), and `wedge_clear([centre, v_i, v_i+1])` is `0x00A471E0` (no such cell's middle in the place's triangle, by
/// `Geometry::PointInTriangle` `0x004EB070`). Both answer false where the area has no walk grid or one of no cells
/// (0x00A46FE0, 0x00A4720E), so every place the arc leaves open is near-only there. `cell_height(at)` is
/// `Pathfinding::World::GetCellHeight` (`0x00A473A0`: the height of the walk grid's cell the point is in, by
/// `RowOfPoint`, `ColumnOfPoint` and `CellHeight`), 0 where the level has no walk grid or the point is off it
/// (0x00A473EA `FLDZ`, `CellHeight` 0x00A49316), as the exe has it: the slope pass then reads a ring above z 0 against
/// the ground at 0.
pub struct RingWalls<'a> {
    pub ring_clear: &'a dyn Fn(Vec2, f32) -> bool,
    pub wedge_clear: &'a dyn Fn([Vec2; 3]) -> bool,
    pub cell_height: &'a dyn Fn(Vec2) -> f32,
}

/// Where a ring's walls are read: the walk grid of the owner's area in the world, as it stands at the refresh, or walls
/// given.
#[derive(Clone, Copy)]
pub enum Walls<'a> {
    WalkGrid,
    Given(&'a RingWalls<'a>),
}

fn open_ring(_: Vec2, _: f32) -> bool {
    true
}

fn open_wedge(_: [Vec2; 3]) -> bool {
    true
}

fn no_height(_: Vec2) -> f32 {
    0.0
}

impl RingWalls<'static> {
    /// No walls anywhere and every cell's height 0 (`GetCellHeight` with no walk grid, 0x00A473EA): no place is
    /// near-only for a ring at z 0.
    pub fn open() -> Self {
        Self {
            ring_clear: &open_ring,
            wedge_clear: &open_wedge,
            cell_height: &no_height,
        }
    }
}

/// The near-only marks of one ring in use (`RefreshMeleeRing` `0x006AC510`, after the disabled arc `0x007CB240`): where
/// the whole ring is clear (`0x00A46FC0` with the ring's stored radius, flags 0 and 0) every mark goes
/// (`MeleeRing::ClearNearOnly` `0x007CB1A0`); else each place the arc leaves open is near-only exactly when a wall
/// cell's middle lies in its triangle (`0x00A471E0` over the centre and the place's two vertices, centre + (sin 9i, cos
/// 9i) * radius), a disabled place keeping its old mark. Then, either way, the slope pass (0x006AC7C7-0x006AC8BD): each
/// place neither disabled (+8, 0x006AC7DC) nor near-only (+9, 0x006AC7F8) takes its middle (`MeleeRing::PlaceMiddle`
/// 0x007CB620, halfway between its two vertices) at the walk grid's cell height there (0x006AC846,
/// [`RingWalls::cell_height`]) and is near-only when that point is more than 60 degrees above or below the ring's
/// centre (0x006AC880 `Vector3::Elevation` of the normalised difference, 0x006AC89D; the mark 0x006AC8B2).
fn mark_near(ring: &mut Ring, walls: &RingWalls<'_>) {
    let (centre3, radius) = (ring.centre, ring.radius);
    let centre = centre3.xy();
    if (walls.ring_clear)(centre, radius) {
        for place in &mut ring.places {
            place.near_only = false;
        }
    } else {
        for (p, place) in ring.places.iter_mut().enumerate() {
            if !place.disabled {
                place.near_only = !(walls.wedge_clear)([
                    centre,
                    ring_vertex(centre, radius, p),
                    ring_vertex(centre, radius, (p + 1) % PLACES),
                ]);
            }
        }
    }
    for (p, place) in ring.places.iter_mut().enumerate() {
        if place.disabled || place.near_only {
            continue;
        }
        let middle = place_middle(centre3, radius, p);
        let z = (walls.cell_height)(middle.xy());
        let Vec3 { x: cx, y: cy, z: cz } = centre3;
        // `Vector3::Elevation` (0x004EE5A0) of the direction as `Vector3::Normalized` gives it (0x00451A30).
        let d = Vec3::new(middle.x - cx, middle.y - cy, z - cz);
        if d.normalized().elevation().abs() > SLOPE_DEGREES {
            place.near_only = true;
        }
    }
}

/// `CCCreature::RefreshMeleeRing` (`0x006AC510`), the owner's own, from `CCCreature::Update` (0x006BE83B, the loop on
/// +0xB48..+0xB4C) in the statue block, so an owner whose update does not run this frame (its turn in the time slice,
/// `World_Update` 0x0064B010; a statue, a non-combatant, one in no AI level list) keeps its rings as they were. In
/// order:
/// 1. the centres made again for a creature whose visible byte (+0x1AC) is clear (0x006AC51F, CALL 0x006AC54C): a shown
///    one's are the client update's (CALL 0x006BD5F4), made before the updates;
/// 2. a ring with no claimant (0x006AC579) that is not update-always (0x006AC583) is emptied (`MeleeRing::Clear`
///    0x007CBDD0), bodies, marks and disabled arc and all;
/// 3. any other has its disabled arc marked from the owner's facing now ([`Ring::mark_disabled_arc`]), then its
///    near-only places ([`mark_near`], the walls `walls` gives), then the bodies (`MeleeRing::MarkPerceivedBody`
///    `0x007CC870`) of the creatures its owner perceives, every id of its set that is a creature, in ascending id up to
///    the owner's own.
pub fn refresh_melee_ring(world: &mut World, tables: &dyn Data, owner: u32, walls: Walls<'_>) {
    #[cfg(test)]
    build_if_never_built(world, tables, owner);
    if world.model_state(owner).is_some_and(|o| !o.scene.shown()) {
        update_melee_ring_centre(world, owner); // CALL 0x006AC54C
    }
    let Some(mut rings) = rings_of_mut(world, owner).map(std::mem::take) else {
        return;
    };
    let face = world.place(owner).map_or(0.0, ring_facing);
    let area = world.place(owner).map(|o| o.area);
    // The owner's area's grid (`AreaGridMap::Find` 0x00A486A0 in 0x00A46FC0, 0x00A471E0 and 0x00A473A0), as it stands
    // now.
    let grid = area.and_then(|a| world.area_grids().get(a));
    let ring_clear = |c: Vec2, r: f32| grid.is_some_and(|g| g.is_free_with(c, r, false, false));
    let wedge_clear = |t: [Vec2; 3]| grid.is_some_and(|g| g.triangle_clear(t));
    let cell_height = |at: Vec2| grid.map_or(0.0, |g| g.cell_height(at));
    let on_grid = RingWalls {
        ring_clear: &ring_clear,
        wedge_clear: &wedge_clear,
        cell_height: &cell_height,
    };
    let walls = match walls {
        Walls::WalkGrid => &on_grid,
        Walls::Given(walls) => walls,
    };
    refresh_rings(&mut rings, face, walls, perceived_bodies(world, tables, owner));
    if let Some(r) = rings_of_mut(world, owner) {
        *r = rings;
    }
}

fn refresh_rings(
    rings: &mut MeleeRings,
    face: f32,
    walls: &RingWalls<'_>,
    bodies: impl IntoIterator<Item = (u32, Vec3, f32)>,
) {
    let in_use = |ring: &Ring| !ring.unclaimed() || ring.row.always;
    for ring in &mut rings.rings {
        if in_use(ring) {
            ring.mark_disabled_arc(face);
            mark_near(ring, walls);
        } else {
            ring.clear();
        }
    }
    if rings.rings.iter().any(in_use) {
        // Each ring sees bodies in perception order. Body marks leave the claimant list intact.
        for (who, at, space) in bodies {
            for ring in rings.rings.iter_mut().filter(|ring| in_use(ring)) {
                ring.mark_perceived_body(who, at, space);
            }
        }
    }
}

/// The bodies a refresh marks: the owner's perceived set (+0xC18, a `std::set`) walked in ascending id (0x006AC8F8 the
/// first, 0x006AC971 the next), each id that resolves to a creature (0x006AC91E, `GetCreatureById`) with its place and
/// PersonalSpace (slot 0x9C). The walk stops at the owner's own id (0x006AC908 `CMP ESI, EAX; JZ` out of the loop): an
/// id after it is not marked. The order is seen: a body marked earlier keeps a place against a later one at the same
/// distance, and keeps a guard mark the later one would have made.
fn perceived_bodies<'a>(
    world: &'a World,
    tables: &'a dyn Data,
    owner: u32,
) -> impl Iterator<Item = (u32, Vec3, f32)> + 'a {
    world
        .creature(owner)
        .into_iter()
        .flat_map(|creature| creature.perception.perceived())
        .take_while(move |&who| who != owner)
        .filter_map(|who| {
            world.get(who).filter(|o| o.kind == ObjectType::Creature)?;
            Some((who, world.place(who)?.position, reach::per_space(world, tables, who)))
        })
}

/// `MeleeRings::ClearBody` (0x007CBC50): `who` taken off every ring of `owner`, as `UpdatePerception` (0x006B89B0, at
/// 0x006B8BF6) does for each creature it loses: until then a body keeps the places it was last marked on.
pub(crate) fn clear_body(world: &mut World, owner: u32, who: u32) {
    if let Some(rings) = rings_of_mut(world, owner) {
        rings.clear_body(who);
    }
}

/// [`refresh_melee_ring`] for every creature whose rings are built, by id, where its update reaches the statue block:
/// what a test of the rings runs in place of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn refresh_bodies(f: &mut crate::scripting::commands::Functions<'_>, walls: &RingWalls<'_>) {
    let ecs = f.game.world.ecs_mut();
    let mut query = ecs.query::<(&ObjectId, &CreatureData)>();
    let mut owners: Vec<u32> = query
        .iter(ecs)
        .filter(|(_, creature)| creature.melee_rings.built())
        .map(|(id, _)| id.0)
        .collect();
    owners.sort_unstable();
    for owner in owners {
        if crate::frame::turn_of(f.game.world, owner).is_some_and(|t| t.statue_block) {
            crate::game::combat::melee_ring::refresh_melee_ring(
                f.game.world,
                f.game.tables(),
                owner,
                Walls::Given(walls),
            );
        }
    }
}
