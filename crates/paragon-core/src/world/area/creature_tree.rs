//! The area's creature tree: the creatures of the controlled creature's area as a k-d tree, which the sphere queries
//! answer from (a creature's perception newcomers, GetClusterCenter, the aimed area of an ability, the creatures in a
//! mover's way).
//!
//! What it holds: per area (`CCArea` +0x584, kept in [`crate::world::area_objects::Area`]), a tree whose branches split
//! the creatures on x then y and keep the rooms seen from the rooms their creatures stood in, and whose leaves hold a
//! creature and whether it was alive and active when the tree was built.
//!
//! What happens, in order:
//! 1. Once a frame, before the creatures' updates, the controlled creature's area builds its tree again from the
//!    creatures in a room, taken in the order they joined the area ([`rebuild_creature_trees`]); every other area keeps
//!    the tree it was last built with.
//! 2. A creature that leaves its area is taken out of its leaf, the leaf found by descending on where it stands then
//!    ([`World::remove_from_creature_tree`]).
//! 3. A query walks the tree from the asker's side of each split ([`creatures_near`]); a leaf answers its creature
//!    where it stands now, if it was alive and active at the build and is within the radius.
//!
//! So a creature made or brought in since the build is not met until the next one, and one that left is not met at all.
//!
//! In the exe: `CCArea::RebuildCreatureTree` 0x00686C10, `BuildCreatureTreeNode` 0x00685D20,
//! `KDCreatureList::PartitionAt` 0x0067B580, `KDCreatureBranch::Set` 0x0067F960, `GetNodeMasks` 0x0067E420,
//! `SpatialQuerySphere` 0x00686F70, `SpatialQueryNode` 0x00685B50, `KDCreatureTree::RemoveCreature` 0x0067B4F0; DAOLib
//! dev/script_commands/effect_access.md, "The area's creature tree".

use crate::math::Vec3;
use crate::world::World;
use crate::world::rooms::RoomMask;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::{ObjectId, Objects};
use bevy_ecs::change_detection::Mut;
use bevy_ecs::query::QueryState;
use bevy_ecs::world::FromWorld;

/// A creature in the tree's build: its id, its place then and whether the walk may take it.
type Member = (u32, Vec3, bool);

/// The tree's axes: a branch splits on x, its children on y, theirs on x again.
const X: usize = 0;
const Y: usize = 1;

/// An area's creature tree (`KDCreatureBranch` / `KDCreatureNode`), walked in its own order, not by distance nor by id:
/// whoever the walk meets first is announced first, and a creature's first combat round is run on its first hostile
/// APPEAR (#304: vanilla's hurlocks go for Shale, met first, though the hero is nearer and more hated). The exe's nodes
/// are linked lists in the two sort orders (`KDCreatureNode::LinkSorted` 0x0067A270); the sorted vectors of
/// [`CreatureTree::build`] hold the same orders.
#[derive(Clone, Debug)]
pub enum CreatureTree {
    /// A creature, none once it left the area (`RemoveCreature` 0x0067B4F0 clears the entry), and whether the walk may
    /// take it: the flags of the build (dead, bit 0, and active, bit 2; taken with bit 0 clear and bit 2 set,
    /// 0x00685B50).
    Leaf { creature: Option<u32>, live: bool },
    Branch {
        axis: usize,
        split: f32,
        /// The rooms either child's mask holds as of the build (`KDCreatureBranch::Set` 0x0067F960 fills the second
        /// half of +0x18 alone, the rooms each room sees).
        rooms: RoomMask,
        left: Box<Self>,
        right: Box<Self>,
    },
}

/// What the host answers for a creature's room, for the creature trees: the rooms that room sees, the second half of
/// its mask (room +0x288: the room's own bit and those of its visibility list, `IRoomLayout::BuildVisibilityMasks`
/// 0x00A28FC0; every bit for a terrain chunk, 0x00A29097), as the creature stands now. No bit for a creature in no room
/// (+0x41C null). [`RoomMask::ALL`] where the host has no rooms.
pub type RoomsSeen<'a> = &'a dyn Fn(&World, u32) -> RoomMask;

/// `KDCreatureList::PartitionAt` 0x0067B580: a list split at `split` on `axis`, walked in its own order while fewer
/// than `limit` have gone left: a member above the split goes right, any other left; what is left unwalked goes right
/// as it stands.
fn partition_at(list: &mut [Member], axis: usize, split: f32, limit: usize, scratch: &mut Vec<Member>) -> usize {
    scratch.clear();
    let (mut left, mut at) = (0, 0);
    while at < list.len() && left < limit {
        let member = list[at];
        if member.1.to_array()[axis] > split {
            scratch.push(member);
        } else {
            list[left] = member;
            left += 1;
        }
        at += 1;
    }
    list[left..at].copy_from_slice(scratch);
    left
}

/// Cap on pooled `Box<CreatureTree>` nodes kept in `TreeBuild` so memory stays bounded across area transitions.
const MAX_SPARE_BOXES: usize = 1024;

/// A recycled heap allocation for a `CreatureTree` branch child, reused across frame rebuilds.
struct SpareNode(Box<CreatureTree>);

// Keep the unordered input in area join order for both MSVC sorts. Reuse the two sorted lists,
// the partition buffer, pooled child boxes, and the previous tree after the replacement has been published.
#[derive(Default, bevy_ecs::resource::Resource)]
struct TreeBuild {
    ylist: Vec<Member>,
    xlist: Vec<Member>,
    partition: Vec<Member>,
    spare: Option<CreatureTree>,
    spare_boxes: Vec<SpareNode>,
}

#[derive(bevy_ecs::resource::Resource)]
struct SceneCreaturesQuery(
    QueryState<
        (&'static ObjectId, &'static Object, &'static Place),
        bevy_ecs::query::With<crate::game::combat::CreatureData>,
    >,
);

impl FromWorld for SceneCreaturesQuery {
    fn from_world(ecs: &mut bevy_ecs::world::World) -> Self {
        Self(ecs.query_filtered())
    }
}

impl CreatureTree {
    /// The build (`CCArea::RebuildCreatureTree` 0x00686C10): the members sorted on y and on x, each from the area's
    /// member order, then split from the root on x. The sorts (0x00680C00, 0x00680CF0) are MSVC 8's `std::sort` with a
    /// strict `<` on the coordinate alone ([`crate::msvc_sort::sort`]): up to 32 members an insertion sort, so ties
    /// keep the order the creatures joined the area in; over 32 the introsort's own order of ties (0x00686D3D). `room`
    /// is a creature's room's mask as the build finds it ([`RoomsSeen`]), which the branches keep. The root splits on x. None for no member.
    fn build(build: &mut TreeBuild, room: &dyn Fn(u32) -> RoomMask) -> Option<Self> {
        if build.xlist.is_empty() {
            return None;
        }
        build.ylist.clear();
        build.ylist.extend_from_slice(&build.xlist);
        for (axis, list) in [(Y, &mut build.ylist), (X, &mut build.xlist)] {
            crate::msvc_sort::sort(list, |a: &Member, b: &Member| {
                a.1.to_array()[axis] < b.1.to_array()[axis]
            });
        }
        let mut tree = build.spare.take().unwrap_or_else(Self::empty);
        if tree.build_node(
            &mut build.ylist,
            &mut build.xlist,
            X,
            &mut build.partition,
            &mut build.spare_boxes,
            room,
        ) {
            Some(tree)
        } else {
            build.spare = Some(tree);
            None
        }
    }

    fn empty() -> Self {
        Self::Leaf {
            creature: None,
            live: false,
        }
    }

    fn take_box(pool: &mut Vec<SpareNode>) -> Box<Self> {
        pool.pop().map_or_else(|| Box::new(Self::empty()), |node| node.0)
    }

    fn recycle_children(&mut self, pool: &mut Vec<SpareNode>) {
        if matches!(self, Self::Branch { .. })
            && let Self::Branch { left, right, .. } = std::mem::replace(self, Self::empty())
        {
            if pool.len() < MAX_SPARE_BOXES {
                pool.push(SpareNode(left));
            }
            if pool.len() < MAX_SPARE_BOXES {
                pool.push(SpareNode(right));
            }
        }
    }

    /// Split the active axis at the middle of its extent (0x0067B6F0), and partition the other
    /// axis stably at the left tail's coordinate (0x00685D95), keeping the original split ties.
    fn build_node(
        &mut self,
        ylist: &mut [Member],
        xlist: &mut [Member],
        axis: usize,
        scratch: &mut Vec<Member>,
        pool: &mut Vec<SpareNode>,
        room: &dyn Fn(u32) -> RoomMask,
    ) -> bool {
        let (work, other) = if axis == X {
            (&*xlist, &mut *ylist)
        } else {
            (&*ylist, &mut *xlist)
        };
        if work.is_empty() {
            return false;
        }
        if work.len() == 1 {
            self.recycle_children(pool);
            *self = Self::Leaf {
                creature: Some(work[0].0),
                live: work[0].2,
            };
            return true;
        }
        let coordinate = |m: &Member| m.1.to_array()[axis];
        let (first, last) = (coordinate(&work[0]), coordinate(&work[work.len() - 1]));
        let middle = (last - first) * 0.5 + first;
        let n = 1 + work[1..].iter().take_while(|m| coordinate(m) < middle).count();
        let split = coordinate(&work[n - 1]);
        let other_n = partition_at(other, axis, split, n, scratch);

        if !matches!(self, Self::Branch { .. }) {
            *self = Self::Branch {
                axis,
                split,
                rooms: RoomMask(0),
                left: Self::take_box(pool),
                right: Self::take_box(pool),
            };
        }
        let Self::Branch {
            axis: old_axis,
            split: old_split,
            rooms,
            left,
            right,
        } = self
        else {
            unreachable!();
        };
        let (yn, xn) = if axis == X { (other_n, n) } else { (n, other_n) };
        let (ly, ry) = ylist.split_at_mut(yn);
        let (lx, rx) = xlist.split_at_mut(xn);
        if !left.build_node(ly, lx, 1 - axis, scratch, pool, room)
            || !right.build_node(ry, rx, 1 - axis, scratch, pool, room)
        {
            return false;
        }
        *old_axis = axis;
        *old_split = split;
        *rooms = RoomMask(left.rooms(room).0 | right.rooms(room).0);
        true
    }

    /// `KDCreatureBranch::GetNodeMasks` (0x0067E420) as `Set` asks it of each child at the build: a branch's own mask
    /// (+0x18), a leaf's creature's room's (+0x41C, its mask's second half; none for a creature in no room,
    /// 0x0067E499).
    fn rooms(&self, room: &dyn Fn(u32) -> RoomMask) -> RoomMask {
        match self {
            Self::Branch { rooms, .. } => *rooms,
            Self::Leaf { creature, .. } => creature.map_or(RoomMask(0), room),
        }
    }

    /// The sphere query's walk (`CCArea::SpatialQueryNode` 0x00685B50): a branch whose mask shares no room with `query`
    /// (`RoomMask::IntersectsRoomMask` 0x0067A400) is passed by with all under it; else the centre's side first (right
    /// where the centre is past the split), the other only where the split is within the radius. A leaf takes its
    /// creature where it stands now (+0x120, `DistanceSquared` at 0x00685C9A), within the radius inclusive, if it was
    /// alive and active at the build; the creature's own room test (0x0067A3C0, its room as it is now) is the callers'
    /// `view`.
    fn walk(
        &self,
        place: &impl Fn(u32) -> Option<Vec3>,
        query: RoomMask,
        centre: Vec3,
        radius_sq: f32,
        out: &mut Vec<u32>,
    ) {
        match self {
            Self::Leaf { creature, live } => {
                let Some(id) = creature.filter(|_| *live) else { return };
                if place(id).is_some_and(|at| at.distance_squared(centre) <= radius_sq) {
                    out.push(id);
                }
            }
            Self::Branch {
                axis,
                split,
                rooms,
                left,
                right,
            } => {
                if rooms.0 & query.0 == 0 {
                    return;
                }
                let gap = split - centre.to_array()[*axis];
                let (near, far) = if gap < 0.0 { (right, left) } else { (left, right) };
                near.walk(place, query, centre, radius_sq, out);
                if gap * gap <= radius_sq {
                    far.walk(place, query, centre, radius_sq, out);
                }
            }
        }
    }

    /// `KDCreatureTree::RemoveCreature` (0x0067B4F0): down from the root on the side `at` (the creature's place as it
    /// leaves) falls on, right where the split is below it (0x0067B53C), to a leaf, which is cleared only if it holds
    /// the creature. A creature that crossed a split since the build is not found, and its leaf keeps it.
    fn remove(&mut self, creature: u32, at: Vec3) {
        match self {
            Self::Leaf { creature: held, .. } => {
                if *held == Some(creature) {
                    *held = None;
                }
            }
            Self::Branch {
                axis,
                split,
                left,
                right,
                ..
            } => {
                let side = if *split < at.to_array()[*axis] { right } else { left };
                side.remove(creature, at);
            }
        }
    }

    /// Replaces `old` with `new` in any leaf that holds it (`World::rekey`).
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        match self {
            Self::Leaf { creature, .. } => {
                if *creature == Some(old) {
                    *creature = Some(new);
                }
            }
            Self::Branch { left, right, .. } => {
                left.rekey(old, new);
                right.rekey(old, new);
            }
        }
    }
}

/// Each area's creatures as the frame's rebuild found them, in id order: the creatures of the area's physics scene,
/// whose controllers `Controller::move` (0x10005FC0, nxcharacter.dll) walks for a mover's sweep
/// ([`crate::ai::movement::obstacles`]), so a mover's obstacles are its area's and no scan of the world. Whether each
/// has a controller and blocks is asked live there.
#[derive(Debug, Default, bevy_ecs::resource::Resource)]
pub struct SceneCreatures(std::collections::HashMap<u32, Vec<u32>>);

impl SceneCreatures {
    /// The area's creatures as the last rebuild found them (none before one).
    pub fn of(&self, area: u32) -> &[u32] {
        self.0.get(&area).map_or(&[], Vec::as_slice)
    }

    /// A creature made in the area since the rebuild, put in its id order.
    pub(crate) fn join(&mut self, area: u32, id: u32) {
        let list = self.0.entry(area).or_default();
        if let Err(at) = list.binary_search(&id) {
            list.insert(at, id);
        }
    }

    /// Follows [`World::rekey`] for both area keys and each area's sorted creature id list.
    pub(crate) fn rekey(&mut self, old: u32, new: u32) {
        if let Some(list) = self.0.remove(&old) {
            self.0.insert(new, list);
        }
        for list in self.0.values_mut() {
            if let Ok(at) = list.binary_search(&old) {
                list.remove(at);
                if let Err(insert_at) = list.binary_search(&new) {
                    list.insert(insert_at, new);
                }
            }
        }
    }
}

/// The rebuild, once a frame: `World_Update` (0x0064B010, at 0x0064B05F) before the creatures' updates, not while
/// paused, in whatever game mode, of the controlled creature's area alone (`GetControlledCreatureArea` gates it,
/// 0x00686C31): every other area keeps the tree it was last built with. The members are the area's creatures in a room
/// (`view` of itself, +0x41C), in the order they joined the area (its mobile list, +0x680, whose items and projectiles
/// are no creature); the dead and inactive are built in, as they shape the splits, each leaf keeping whether it is
/// alive and active now. `rooms` gives each member's room's mask as it stands now, which the branches keep until the
/// next rebuild. The scene's creatures ([`SceneCreatures`]) are gathered in the same pass.
pub fn rebuild_creature_trees(world: &mut World, view: &dyn Fn(&World, u32, u32) -> bool, rooms: RoomsSeen<'_>) {
    let ecs = world.ecs_mut();
    ecs.init_resource::<SceneCreaturesQuery>();
    ecs.resource_scope(|ecs, mut query: Mut<SceneCreaturesQuery>| {
        ecs.resource_scope(|ecs, mut scenes: Mut<SceneCreatures>| {
            scenes.0.values_mut().for_each(Vec::clear);
            for (id, object, place) in query.0.iter(ecs) {
                if object.kind == ObjectType::Creature {
                    scenes.0.entry(place.area).or_default().push(id.0);
                }
            }
            scenes.0.retain(|_, creatures| {
                creatures.sort_unstable();
                !creatures.is_empty()
            });
        });
    });
    let Some(area) = world
        .place(crate::game::party::selection::controlled(world.party_state()))
        .map(|o| o.area)
    else {
        return; // no controlled creature's area: no rebuild (0x00686C31)
    };
    let mut build = std::mem::take(world.ecs_mut().get_resource_or_init::<TreeBuild>().into_inner());
    build.xlist.clear();
    {
        let ecs = world.ecs();
        let objects = ecs.resource::<Objects>();
        build.xlist.extend(world.mobile_objects(area).iter().filter_map(|&id| {
            let entity = objects.entity(id)?;
            if ecs.get::<Object>(entity)?.kind != ObjectType::Creature || !view(world, id, id) {
                return None;
            }
            let place = ecs.get::<Place>(entity)?;
            let activity = ecs.get::<crate::world::state::activity::Activity>(entity)?;
            let live = activity.active && crate::world::properties::health_from_properties(ecs.get(entity)) > 0;
            Some((id, place.position, live))
        }));
    }
    let tree = CreatureTree::build(&mut build, &|id| rooms(world, id));
    if let Some(old) = std::mem::replace(&mut world.area_entry(area).tree, tree) {
        build.spare = Some(old);
    }
    *world.ecs_mut().resource_mut::<TreeBuild>() = build;
}

/// The creatures of an area's tree a sphere query about `centre` meets, in the walk's order
/// (`CCArea::SpatialQuerySphere` 0x00686F70). None where the area has no tree (0x00686F70 walks only a set root).
/// `query` is the mask of the room the query is made from (its first argument, a room's +0x278: [`RoomsSeen`]'s answer
/// for it).
pub fn creatures_near(world: &World, area: u32, query: RoomMask, centre: Vec3, radius: f32) -> Vec<u32> {
    let mut met = Vec::new();
    creatures_near_into(world, area, query, centre, radius, &mut met);
    met
}

/// Appends a sphere query's results in the tree's walk order.
pub fn creatures_near_into(world: &World, area: u32, query: RoomMask, centre: Vec3, radius: f32, met: &mut Vec<u32>) {
    if let Some(tree) = world.area_lists(area).and_then(|a| a.tree.as_ref()) {
        let ecs = world.ecs();
        let objects = ecs.resource::<Objects>();
        let place = |id: u32| ecs.get::<Place>(objects.entity(id)?).map(|o| o.position);
        tree.walk(&place, query, centre, radius * radius, met);
    }
}

impl World {
    /// A creature taken out of its area's tree as it leaves (`CCCreature::RemoveFromArea` 0x006B6E60 ->
    /// `KDCreatureTree::RemoveCreature` 0x0067B4F0), measured where it stands as it goes.
    pub(crate) fn remove_from_creature_tree(&mut self, creature: u32, area: u32) {
        let Some(at) = self.place(creature).map(|o| o.position) else {
            return;
        };
        if let Some(tree) = self.area_objects_mut().0.get_mut(&area).and_then(|a| a.tree.as_mut()) {
            tree.remove(creature, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::rooms::RoomMask;
    use crate::world::state::object::ObjectType;

    /// GameModeExplore::MarkAimedArea 0x00710B90 (0x00710E09): the creatures of the second pass come only from the
    /// area's room query about the aim's centre, a sphere of radius + 5 in three dimensions, inclusive: a creature
    /// beyond it, or one in no room, is not met, and with no tree built nothing is.
    #[test]
    fn game_mode_explore_mark_aimed_area_0x00710b90_meets_only_the_creatures_the_room_query_returns() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let near = w.add(ObjectType::Creature, "near", "near", area, Vec3::new(3.0, 0.0, 0.0));
        // The aiming creature is the controlled one: its area's tree is the one World_Update rebuilds (0x00686C31).
        w.party_state_mut().selection.put(&[near]);
        let high = w.add(ObjectType::Creature, "high", "high", area, Vec3::new(0.0, 0.0, 9.0));
        let homeless = w.add(
            ObjectType::Creature,
            "homeless",
            "homeless",
            area,
            Vec3::new(1.0, 0.0, 0.0),
        );
        assert!(
            super::creatures_near(&w, area, RoomMask::ALL, Vec3::ZERO, 6.0).is_empty(),
            "no tree built"
        );
        super::rebuild_creature_trees(&mut w, &|_, _, id| id != homeless, &|_, _| RoomMask::ALL);
        let met = super::creatures_near(&w, area, RoomMask::ALL, Vec3::ZERO, 6.0);
        assert!(met.contains(&near));
        assert!(!met.contains(&high), "the distance is the sphere's, not the ground's");
        assert!(!met.contains(&homeless), "a creature in no room is not in the tree");
    }

    #[test]
    fn creature_tree_rebuilds_cleanly_across_growth_shrink_and_empty_frames() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let c1 = w.add(ObjectType::Creature, "c1", "c1", area, Vec3::new(0.0, 0.0, 0.0));
        let c2 = w.add(ObjectType::Creature, "c2", "c2", area, Vec3::new(4.0, 0.0, 0.0));
        let c3 = w.add(ObjectType::Creature, "c3", "c3", area, Vec3::new(0.0, 4.0, 0.0));
        let c4 = w.add(ObjectType::Creature, "c4", "c4", area, Vec3::new(4.0, 4.0, 0.0));
        w.party_state_mut().selection.put(&[c1]);

        super::rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
        assert_eq!(
            super::creatures_near(&w, area, RoomMask::ALL, Vec3::ZERO, 10.0).len(),
            4
        );

        // Shrink to a single creature so branch children are recycled into the box pool.
        super::rebuild_creature_trees(&mut w, &|_, _, id| id == c1, &|_, _| RoomMask::ALL);
        assert_eq!(super::creatures_near(&w, area, RoomMask::ALL, Vec3::ZERO, 10.0), [c1]);

        // Empty frame.
        super::rebuild_creature_trees(&mut w, &|_, _, _| false, &|_, _| RoomMask::ALL);
        assert!(super::creatures_near(&w, area, RoomMask::ALL, Vec3::ZERO, 10.0).is_empty());

        // Grow back to all four creatures using recycled nodes.
        super::rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
        let met = super::creatures_near(&w, area, RoomMask::ALL, Vec3::ZERO, 10.0);
        for id in [c1, c2, c3, c4] {
            assert!(met.contains(&id));
        }
    }
}
