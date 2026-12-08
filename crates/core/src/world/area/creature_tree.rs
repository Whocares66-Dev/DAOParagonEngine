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
use crate::world::state::object_table::ObjectId;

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
fn partition_at(list: &[Member], axis: usize, split: f32, limit: usize) -> (Vec<Member>, Vec<Member>) {
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut at = 0;
    while at < list.len() && left.len() < limit {
        // `fVar1 < param_3 == (fVar1 == param_3)`: true only above the split (0x0067B5C8).
        if list[at].1.to_array()[axis] > split {
            right.push(list[at]);
        } else {
            left.push(list[at]);
        }
        at += 1;
    }
    right.extend_from_slice(&list[at..]);
    (left, right)
}

impl CreatureTree {
    /// The build (`CCArea::RebuildCreatureTree` 0x00686C10): the members sorted on y and on x, each from the area's
    /// member order, then split from the root on x. The sorts (0x00680C00, 0x00680CF0) are MSVC 8's `std::sort` with a
    /// strict `<` on the coordinate alone ([`crate::msvc_sort::sort`]): up to 32 members an insertion sort, so ties
    /// keep the order the creatures joined the area in; over 32 the introsort's own order of ties (0x00686D3D). `room`
    /// is a creature's room's mask as the build finds it ([`RoomsSeen`]), which the branches keep. `axis` is the root's
    /// split axis, x for the area's rebuild. None for no member.
    fn build(members: Vec<Member>, axis: usize, room: &dyn Fn(u32) -> RoomMask) -> Option<Self> {
        let sorted = |axis: usize| {
            let mut list = members.clone();
            crate::msvc_sort::sort(&mut list, |a: &Member, b: &Member| {
                a.1.to_array()[axis] < b.1.to_array()[axis]
            });
            list
        };
        Self::node(sorted(Y), sorted(X), axis, room)
    }

    /// `CCArea::BuildCreatureTreeNode` 0x00685D20 (area, ylist, xlist, axis): one member is a leaf (0x00685D40), none
    /// no node (0x00685D4B). Otherwise the axis's own list splits at the middle of its extent (`SplitAtMiddle`
    /// 0x0067B6F0: the first always goes left, then those below `(last - first) * 0.5 + first`), the split is the left
    /// tail's coordinate, and the other list is partitioned at that split with the left count as its limit
    /// ([`partition_at`], 0x00685D95), which gives the same two sets except where members tie on the split. The
    /// branch's mask takes the rooms of both children's ([`CreatureTree::rooms`], ORed in at 0x0067F99D-0x0067F9D2).
    fn node(ylist: Vec<Member>, xlist: Vec<Member>, axis: usize, room: &dyn Fn(u32) -> RoomMask) -> Option<Self> {
        let work = if axis == X { &xlist } else { &ylist };
        match work.len() {
            0 => None,
            1 => Some(Self::Leaf {
                creature: Some(work[0].0),
                live: work[0].2,
            }),
            _ => {
                let coordinate = |m: &Member| m.1.to_array()[axis];
                let (first, last) = (coordinate(&work[0]), coordinate(&work[work.len() - 1]));
                let middle = (last - first) * 0.5 + first;
                let n = 1 + work[1..].iter().take_while(|m| coordinate(m) < middle).count();
                let split = coordinate(&work[n - 1]);
                let (left_work, right_work) = (work[..n].to_vec(), work[n..].to_vec());
                let other = if axis == X { &ylist } else { &xlist };
                let (left_other, right_other) = partition_at(other, axis, split, n);
                let (left, right) = if axis == X {
                    ((left_other, left_work), (right_other, right_work))
                } else {
                    ((left_work, left_other), (right_work, right_other))
                };
                let next = 1 - axis;
                let left = Self::node(left.0, left.1, next, room)?;
                let right = Self::node(right.0, right.1, next, room)?;
                Some(Self::Branch {
                    axis,
                    split,
                    rooms: RoomMask(left.rooms(room).0 | right.rooms(room).0),
                    left: Box::new(left),
                    right: Box::new(right),
                })
            }
        }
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
        place: &dyn Fn(u32) -> Option<Vec3>,
        query: RoomMask,
        centre: Vec3,
        radius: f32,
        out: &mut Vec<u32>,
    ) {
        match self {
            Self::Leaf { creature, live } => {
                let Some(id) = creature.filter(|_| *live) else { return };
                if place(id).is_some_and(|at| at.distance_squared(centre) <= radius * radius) {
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
                near.walk(place, query, centre, radius, out);
                if gap * gap <= radius * radius {
                    far.walk(place, query, centre, radius, out);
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
}

/// The rebuild, once a frame: `World_Update` (0x0064B010, at 0x0064B05F) before the creatures' updates, not while
/// paused, in whatever game mode, of the controlled creature's area alone (`GetControlledCreatureArea` gates it,
/// 0x00686C31): every other area keeps the tree it was last built with. The members are the area's creatures in a room
/// (`view` of itself, +0x41C), in the order they joined the area (its mobile list, +0x680, whose items and projectiles
/// are no creature); the dead and inactive are built in, as they shape the splits, each leaf keeping whether it is
/// alive and active now. `rooms` gives each member's room's mask as it stands now, which the branches keep until the
/// next rebuild. The scene's creatures ([`SceneCreatures`]) are gathered in the same pass.
pub fn rebuild_creature_trees(world: &mut World, view: &dyn Fn(&World, u32, u32) -> bool, rooms: RoomsSeen<'_>) {
    let mut scenes: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    let ecs = world.ecs_mut();
    let mut query = ecs.query::<(&ObjectId, &Object, &Place)>();
    for (id, object, place) in query.iter(ecs) {
        if object.kind == ObjectType::Creature {
            scenes.entry(place.area).or_default().push(id.0);
        }
    }
    for creatures in scenes.values_mut() {
        creatures.sort_unstable();
    }
    *world.scene_creatures_mut() = SceneCreatures(scenes);
    let Some(area) = world
        .place(crate::game::party::selection::controlled(world.party_state()))
        .map(|o| o.area)
    else {
        return; // no controlled creature's area: no rebuild (0x00686C31)
    };
    let members: Vec<Member> = world
        .mobile_objects(area)
        .iter()
        .filter(|&&id| world.get(id).is_some_and(|o| o.kind == ObjectType::Creature) && view(world, id, id))
        .filter_map(|&id| {
            let (place, a) = (world.place(id)?, world.activity(id)?);
            Some((id, place.position, a.active && !world.creature_dead(id)))
        })
        .collect();
    let tree = CreatureTree::build(members, X, &|id| rooms(world, id));
    world.area_entry(area).tree = tree;
}

/// The creatures of an area's tree a sphere query about `centre` meets, in the walk's order
/// (`CCArea::SpatialQuerySphere` 0x00686F70). None where the area has no tree (0x00686F70 walks only a set root).
/// `query` is the mask of the room the query is made from (its first argument, a room's +0x278: [`RoomsSeen`]'s answer
/// for it).
pub fn creatures_near(world: &World, area: u32, query: RoomMask, centre: Vec3, radius: f32) -> Vec<u32> {
    let mut met = Vec::new();
    if let Some(tree) = world.area_lists(area).and_then(|a| a.tree.as_ref()) {
        tree.walk(
            &|id| world.place(id).map(|o| o.position),
            query,
            centre,
            radius,
            &mut met,
        );
    }
    met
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
}
