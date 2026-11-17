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
//! 3. A query walks the tree from the asker's side of each split ([`creatures_near`]); a leaf answers its creature where
//!    it stands now, if it was alive and active at the build and is within the radius.
//!
//! So a creature made or brought in since the build is not met until the next one, and one that left is not met at all.
//!
//! In the exe: `CCArea::RebuildCreatureTree` 0x00686C10, `BuildCreatureTreeNode` 0x00685D20, `KDCreatureList::PartitionAt`
//! 0x0067B580, `KDCreatureBranch::Set` 0x0067F960, `GetNodeMasks` 0x0067E420, `SpatialQuerySphere` 0x00686F70,
//! `SpatialQueryNode` 0x00685B50, `KDCreatureTree::RemoveCreature` 0x0067B4F0; DAOLib dev/script_commands/effect_access.md,
//! "The area's creature tree".

use crate::math::Vec3;
use crate::world::World;
use crate::world::rooms::RoomMask;
use crate::world::state::object::ObjectType;

/// A creature in the tree's build: its id, its place then and whether the walk may take it.
type Member = (u32, Vec3, bool);

/// The tree's axes: a branch splits on x, its children on y, theirs on x again.
const X: usize = 0;
const Y: usize = 1;

/// An area's creature tree (`KDCreatureBranch` / `KDCreatureNode`), walked in its own order, not by distance nor by id:
/// whoever the walk meets first is announced first, and a creature's first combat round is run on its first hostile APPEAR
/// (#304: vanilla's hurlocks go for Shale, met first, though the hero is nearer and more hated). The exe's nodes are linked
/// lists in the two sort orders (`KDCreatureNode::LinkSorted` 0x0067A270); the sorted vectors of [`CreatureTree::build`] hold
/// the same orders.
#[derive(Clone, Debug)]
pub enum CreatureTree {
    /// A creature, none once it left the area (`RemoveCreature` 0x0067B4F0 clears the entry), and whether the walk may take
    /// it: the flags of the build (dead, bit 0, and active, bit 2; taken with bit 0 clear and bit 2 set, 0x00685B50).
    Leaf { creature: Option<u32>, live: bool },
    Branch {
        axis: usize,
        split: f32,
        /// The rooms either child's mask holds as of the build (`KDCreatureBranch::Set` 0x0067F960 fills the second half of
        /// +0x18 alone, the rooms each room sees).
        rooms: RoomMask,
        left: Box<CreatureTree>,
        right: Box<CreatureTree>,
    },
}

/// What the host answers for a creature's room, for the creature trees: the rooms that room sees, the second half of its
/// mask (room +0x288: the room's own bit and those of its visibility list, `IRoomLayout::BuildVisibilityMasks`
/// 0x00A28FC0; every bit for a terrain chunk, 0x00A29097), as the creature stands now. No bit for a creature in no room
/// (+0x41C null). [`RoomMask::ALL`] where the host has no rooms.
pub type RoomsSeen<'a> = &'a dyn Fn(&World, u32) -> RoomMask;

/// `KDCreatureList::PartitionAt` 0x0067B580: a list split at `split` on `axis`, walked in its own order while fewer than
/// `limit` have gone left: a member above the split goes right, any other left; what is left unwalked goes right as it
/// stands.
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
    /// The build (`CCArea::RebuildCreatureTree` 0x00686C10): the members sorted on y and on x, each from the area's member
    /// order, then split from the root on x. The sorts (0x00680C00, 0x00680CF0) are MSVC 8's `std::sort` with a strict `<` on
    /// the coordinate alone ([`crate::msvc_sort::sort`]): up to 32 members an insertion sort, so ties keep the order the
    /// creatures joined the area in; over 32 the introsort's own order of ties (0x00686D3D). `room` is a creature's room's
    /// mask as the build finds it ([`RoomsSeen`]), which the branches keep. `axis` is the root's split axis, x for the area's
    /// rebuild. None for no member.
    fn build(members: Vec<Member>, axis: usize, room: &dyn Fn(u32) -> RoomMask) -> Option<CreatureTree> {
        let sorted = |axis: usize| {
            let mut list = members.clone();
            crate::msvc_sort::sort(&mut list, |a: &Member, b: &Member| {
                a.1.to_array()[axis] < b.1.to_array()[axis]
            });
            list
        };
        CreatureTree::node(sorted(Y), sorted(X), axis, room)
    }

    /// `CCArea::BuildCreatureTreeNode` 0x00685D20 (area, ylist, xlist, axis): one member is a leaf (0x00685D40), none no node
    /// (0x00685D4B). Otherwise the axis's own list splits at the middle of its extent (`SplitAtMiddle` 0x0067B6F0: the first
    /// always goes left, then those below `(last - first) * 0.5 + first`), the split is the left tail's coordinate, and the
    /// other list is partitioned at that split with the left count as its limit ([`partition_at`], 0x00685D95), which gives
    /// the same two sets except where members tie on the split. The branch's mask takes the rooms of both children's
    /// ([`CreatureTree::rooms`], ORed in at 0x0067F99D-0x0067F9D2).
    fn node(
        ylist: Vec<Member>,
        xlist: Vec<Member>,
        axis: usize,
        room: &dyn Fn(u32) -> RoomMask,
    ) -> Option<CreatureTree> {
        let work = if axis == X { &xlist } else { &ylist };
        match work.len() {
            0 => None,
            1 => Some(CreatureTree::Leaf {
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
                let left = CreatureTree::node(left.0, left.1, next, room)?;
                let right = CreatureTree::node(right.0, right.1, next, room)?;
                Some(CreatureTree::Branch {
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
    /// (+0x18), a leaf's creature's room's (+0x41C, its mask's second half; none for a creature in no room, 0x0067E499).
    fn rooms(&self, room: &dyn Fn(u32) -> RoomMask) -> RoomMask {
        match self {
            CreatureTree::Branch { rooms, .. } => *rooms,
            CreatureTree::Leaf { creature, .. } => creature.map_or(RoomMask(0), room),
        }
    }

    /// The sphere query's walk (`CCArea::SpatialQueryNode` 0x00685B50): a branch whose mask shares no room with `query`
    /// (`RoomMask::IntersectsRoomMask` 0x0067A400) is passed by with all under it; else the centre's side first (right
    /// where the centre is past the split), the other only where the split is within the radius. A leaf takes its creature
    /// where it stands now (+0x120, `DistanceSquared` at 0x00685C9A), within the radius inclusive, if it was alive and
    /// active at the build; the creature's own room test (0x0067A3C0, its room as it is now) is the callers' `view`.
    fn walk(
        &self,
        place: &dyn Fn(u32) -> Option<Vec3>,
        query: RoomMask,
        centre: Vec3,
        radius: f32,
        out: &mut Vec<u32>,
    ) {
        match self {
            CreatureTree::Leaf { creature, live } => {
                let Some(id) = creature.filter(|_| *live) else { return };
                if place(id).is_some_and(|at| at.distance_squared(centre) <= radius * radius) {
                    out.push(id);
                }
            }
            CreatureTree::Branch {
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
    /// leaves) falls on, right where the split is below it (0x0067B53C), to a leaf, which is cleared only if it holds the
    /// creature. A creature that crossed a split since the build is not found, and its leaf keeps it.
    fn remove(&mut self, creature: u32, at: Vec3) {
        match self {
            CreatureTree::Leaf { creature: held, .. } => {
                if *held == Some(creature) {
                    *held = None;
                }
            }
            CreatureTree::Branch {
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

/// Each area's creatures as the frame's rebuild found them, in id order: the creatures of the area's physics scene, whose
/// controllers `Controller::move` (0x10005FC0, nxcharacter.dll) walks for a mover's sweep ([`crate::ai::movement::obstacles`]),
/// so a mover's obstacles are its area's and no scan of the world. Whether each has a controller and blocks is asked live
/// there.
#[derive(Debug, Default)]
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

/// The rebuild, once a frame: `World_Update` (0x0064B010, at 0x0064B05F) before the creatures' updates, not while paused,
/// in whatever game mode, of the controlled creature's area alone (`GetControlledCreatureArea` gates it, 0x00686C31): every
/// other area keeps the tree it was last built with. The members are the area's creatures in a room (`view` of itself,
/// +0x41C), in the order they joined the area (its mobile list, +0x680, whose items and projectiles are no creature); the
/// dead and inactive are built in, as they shape the splits, each leaf keeping whether it is alive and active now.
/// `rooms` gives each member's room's mask as it stands now, which the branches keep until the next rebuild. The scene's
/// creatures ([`SceneCreatures`]) are gathered in the same pass.
pub fn rebuild_creature_trees(world: &mut World, view: &dyn Fn(&World, u32, u32) -> bool, rooms: RoomsSeen<'_>) {
    let mut scenes: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for id in world.ids() {
        if let Some(o) = world.get(id).filter(|o| o.kind == ObjectType::Creature) {
            scenes.entry(o.area).or_default().push(id);
        }
    }
    world.scene_creatures = SceneCreatures(scenes);
    let Some(area) = world
        .get(crate::game::party::selection::controlled(world))
        .map(|o| o.area)
    else {
        return; // no controlled creature's area: no rebuild (0x00686C31)
    };
    let members: Vec<Member> = world
        .mobile_objects(area)
        .iter()
        .filter(|&&id| world.get(id).is_some_and(|o| o.kind == ObjectType::Creature) && view(world, id, id))
        .filter_map(|&id| {
            let o = world.get(id)?;
            Some((id, o.position, o.active && !world.creature_dead(id)))
        })
        .collect();
    let tree = CreatureTree::build(members, X, &|id| rooms(world, id));
    world.area_entry(area).tree = tree;
}

/// The creatures of an area's tree a sphere query about `centre` meets, in the walk's order (`CCArea::SpatialQuerySphere`
/// 0x00686F70). None where the area has no tree (0x00686F70 walks only a set root). `query` is the mask of the room the
/// query is made from (its first argument, a room's +0x278: [`RoomsSeen`]'s answer for it).
pub fn creatures_near(world: &World, area: u32, query: RoomMask, centre: Vec3, radius: f32) -> Vec<u32> {
    let mut met = Vec::new();
    if let Some(tree) = world.area_lists(area).and_then(|a| a.tree.as_ref()) {
        tree.walk(&|id| world.get(id).map(|o| o.position), query, centre, radius, &mut met);
    }
    met
}

impl World {
    /// A creature taken out of its area's tree as it leaves (`CCCreature::RemoveFromArea` 0x006B6E60 ->
    /// `KDCreatureTree::RemoveCreature` 0x0067B4F0), measured where it stands as it goes.
    pub(crate) fn remove_from_creature_tree(&mut self, creature: u32, area: u32) {
        let Some(at) = self.get(creature).map(|o| o.position) else {
            return;
        };
        if let Some(tree) = self.areas.get_mut(&area).and_then(|a| a.tree.as_mut()) {
            tree.remove(creature, at);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hero put in a new area, whose id is answered: the controlled creature's area, whose tree the frame builds.
    fn hero_in_an_area(w: &mut World) -> u32 {
        let area = w.add(ObjectType::Area, "here", "here", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        area
    }

    /// The area tree's walk meets the creatures neither by id nor by distance: x splits at the middle of 0..10, the
    /// centre past the split goes right first, then the left's y split (ties in the member vector's order) left first.
    #[test]
    fn newcomers_are_met_in_the_area_trees_walk_order() {
        let tree = CreatureTree::build(
            vec![
                (1, Vec3::new(0.0, 0.0, 0.0), true),
                (2, Vec3::new(10.0, 0.0, 0.0), true),
                (3, Vec3::new(4.0, 0.0, 0.0), true),
            ],
            0,
            &|_| RoomMask::ALL,
        )
        .unwrap();
        let places = [
            (1, Vec3::new(0.0, 0.0, 0.0)),
            (2, Vec3::new(10.0, 0.0, 0.0)),
            (3, Vec3::new(4.0, 0.0, 0.0)),
        ];
        assert_eq!(
            walked_among(&tree, &places, RoomMask::ALL, Vec3::new(6.0, 0.0, 0.0), 20.0),
            [2, 1, 3]
        );
        // The far side is left when its split is beyond the radius, and a leaf beyond it is not taken.
        assert_eq!(
            walked_among(&tree, &places, RoomMask::ALL, Vec3::new(9.0, 0.0, 0.0), 4.5),
            [2]
        );
    }

    /// `KDCreatureBranch` build, `PartitionAt` 0x0067B580 at 0x00685D95: members tied on the split axis give the other axis's
    /// list its own first nodes as the left set, so the leaf under a branch can be a different creature than the working
    /// list's own head: x all equal, so the x list is in id order (1, 2, 3) but the y list is (3, 1, 2).
    #[test]
    fn partition_at_gives_the_other_list_its_own_first_nodes_on_a_tie() {
        let items: Vec<Member> = vec![
            (1, Vec3::new(5.0, 3.0, 0.0), true),
            (2, Vec3::new(5.0, 9.0, 0.0), true),
            (3, Vec3::new(5.0, 1.0, 0.0), true),
        ];
        let tree = CreatureTree::build(items, 0, &|_| RoomMask::ALL).unwrap();
        // x ties: the first of the x list (1) goes left, the others right. The y list's first (3) goes left in its own list, so
        // the left child (one member) is 3 and the right child's members are 1 and 2.
        let CreatureTree::Branch { left, .. } = &tree else {
            panic!()
        };
        assert!(matches!(**left, CreatureTree::Leaf { creature: Some(3), .. }));
    }

    /// The ids of a subtree's leaves, in the tree's left-to-right order, sorted for a set comparison.
    fn leaf_ids(tree: &CreatureTree) -> Vec<u32> {
        fn walk(tree: &CreatureTree, out: &mut Vec<u32>) {
            match tree {
                CreatureTree::Leaf { creature, .. } => out.extend(*creature),
                CreatureTree::Branch { left, right, .. } => {
                    walk(left, out);
                    walk(right, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(tree, &mut out);
        out.sort_unstable();
        out
    }

    /// A root branch's axis, split and its two children's leaf ids, for a build of members at the given x
    /// (y distinct and in id order, so the other list's partition agrees).
    fn root_split(xs: &[f32]) -> (usize, f32, Vec<u32>, Vec<u32>) {
        let items: Vec<Member> = xs
            .iter()
            .enumerate()
            .map(|(i, &x)| (i as u32 + 1, Vec3::new(x, i as f32, 0.0), true))
            .collect();
        let tree = CreatureTree::build(items, 0, &|_| RoomMask::ALL).unwrap();
        let CreatureTree::Branch {
            axis,
            split,
            left,
            right,
            ..
        } = &tree
        else {
            panic!()
        };
        (*axis, *split, leaf_ids(left), leaf_ids(right))
    }

    /// `SplitAtMiddle` 0x0067B6F0: the list's first member goes left before any comparison (0x0067B73D to 0x0067B751),
    /// so of two members the first is the left child, and the split is its coordinate.
    #[test]
    fn split_at_middle_sends_the_first_member_left() {
        let (_, split, left, right) = root_split(&[0.0, 10.0]);
        assert_eq!((left, right), (vec![1], vec![2]));
        assert_eq!(split, 0.0);
    }

    /// `SplitAtMiddle` 0x0067B6F0: after the first, members go left while strictly below (last - first) * 0.5 + first
    /// (0x0067B72D to 0x0067B747): 4, 5, 7, 12 have the middle 8, so 4, 5 and 7 go left and 7 is the split.
    #[test]
    fn split_at_middle_takes_those_below_the_middle_of_the_extent() {
        let (_, split, left, right) = root_split(&[4.0, 5.0, 7.0, 12.0]);
        assert_eq!((left, right), (vec![1, 2, 3], vec![4]));
        assert_eq!(split, 7.0);
    }

    /// `SplitAtMiddle` 0x0067B6F0: a member exactly at the middle is not below it (JP at 0x0067B76C): 0, 5, 10 have the
    /// middle 5, so the member at 5 goes right with the last.
    #[test]
    fn split_at_middle_sends_a_member_at_the_middle_right() {
        let (_, split, left, right) = root_split(&[0.0, 5.0, 10.0]);
        assert_eq!((left, right), (vec![1], vec![2, 3]));
        assert_eq!(split, 0.0);
    }

    /// `SplitAtMiddle` 0x0067B6F0: the right list is the rest of the input from where the walk stopped, its count the
    /// total less the left's (0x0067B77D to 0x0067B78B).
    #[test]
    fn split_at_middle_sends_the_rest_right() {
        let (_, _, left, right) = root_split(&[0.0, 1.0, 9.0, 10.0, 10.0]);
        assert_eq!(left, [1, 2]);
        assert_eq!(right, [3, 4, 5]);
    }

    /// `SplitAtMiddle` 0x0067B6F0: on a list that ties on its axis the middle is the first's coordinate, which no other
    /// member is below: only the first goes left.
    #[test]
    fn split_at_middle_sends_only_the_first_left_on_a_whole_tie() {
        let (_, split, left, right) = root_split(&[5.0, 5.0, 5.0, 5.0]);
        assert_eq!((left, right), (vec![1], vec![2, 3, 4]));
        assert_eq!(split, 5.0);
    }

    /// `SplitAtMiddle` 0x0067B6F0: axis 0 measures x (+0x120), any other y (+0x124) (JNZ at 0x0067B72B): a build on y
    /// splits at the middle of the y extent, whatever the x.
    #[test]
    fn split_at_middle_measures_the_given_axis() {
        let items: Vec<Member> = vec![
            (1, Vec3::new(9.0, 0.0, 0.0), true),
            (2, Vec3::new(0.0, 1.0, 0.0), true),
            (3, Vec3::new(5.0, 10.0, 0.0), true),
        ];
        let tree = CreatureTree::build(items, 1, &|_| RoomMask::ALL).unwrap();
        let CreatureTree::Branch {
            axis,
            split,
            left,
            right,
            ..
        } = &tree
        else {
            panic!()
        };
        assert_eq!(*axis, 1);
        assert_eq!(*split, 1.0);
        assert_eq!((leaf_ids(left), leaf_ids(right)), (vec![1, 2], vec![3]));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: a working list of one is its member's leaf, its kept flags with it (0x00685D42).
    #[test]
    fn build_creature_tree_node_makes_one_member_a_leaf() {
        let tree = CreatureTree::build(vec![(7, Vec3::new(1.0, 2.0, 3.0), false)], 0, &|_| RoomMask::ALL).unwrap();
        let CreatureTree::Leaf { creature, live } = tree else {
            panic!()
        };
        assert_eq!((creature, live), (Some(7), false));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: an empty working list is no node (JBE 0x00685E3A).
    #[test]
    fn build_creature_tree_node_makes_no_node_of_none() {
        assert!(CreatureTree::build(Vec::new(), 0, &|_| RoomMask::ALL).is_none());
    }

    /// `BuildCreatureTreeNode` 0x00685D20 (area, ylist, xlist, axis): the working list is the x list on axis 0, the y list
    /// otherwise (0x00685D34 to 0x00685D38).
    #[test]
    fn build_creature_tree_node_works_the_axiss_own_list() {
        let (on_y, on_x) = ((1, Vec3::new(0.0, 0.0, 0.0), true), (2, Vec3::new(1.0, 1.0, 0.0), true));
        let all = |_: u32| RoomMask::ALL;
        let x = CreatureTree::node(vec![on_y], vec![on_x], 0, &all).unwrap();
        assert!(matches!(x, CreatureTree::Leaf { creature: Some(2), .. }));
        let y = CreatureTree::node(vec![on_y], vec![on_x], 1, &all).unwrap();
        assert!(matches!(y, CreatureTree::Leaf { creature: Some(1), .. }));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: the split is the left tail's coordinate (0x00685D63 to 0x00685D80), not the
    /// middle: 0, 2, 10 split at 2, though the middle is 5.
    #[test]
    fn build_creature_tree_node_splits_at_the_left_tails_coordinate() {
        let (_, split, _, _) = root_split(&[0.0, 2.0, 10.0]);
        assert_eq!(split, 2.0);
    }

    /// `BuildCreatureTreeNode` 0x00685D20: the branch keeps its axis, the left set as its left child and the right set as
    /// its right (`KDCreatureBranch::Set` 0x0067F960 at 0x00685E2B).
    #[test]
    fn build_creature_tree_node_sets_the_left_set_left_and_its_axis() {
        let (axis, _, left, right) = root_split(&[0.0, 2.0, 10.0]);
        assert_eq!(axis, 0);
        assert_eq!((left, right), (vec![1, 2], vec![3]));
        let items: Vec<Member> = vec![
            (1, Vec3::new(0.0, 0.0, 0.0), true),
            (2, Vec3::new(0.0, 10.0, 0.0), true),
        ];
        let tree = CreatureTree::build(items, 1, &|_| RoomMask::ALL).unwrap();
        let CreatureTree::Branch { axis, left, right, .. } = &tree else {
            panic!()
        };
        assert_eq!(*axis, 1);
        assert_eq!((leaf_ids(left), leaf_ids(right)), (vec![1], vec![2]));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: the children of an x branch split on y, theirs on x again (PUSH 1 at
    /// 0x00685DE8 and 0x00685DFA, PUSH 0 at 0x00685D9E and 0x00685DB0).
    #[test]
    fn build_creature_tree_node_splits_the_children_on_the_other_axis() {
        let items: Vec<Member> = (0..8u32)
            .map(|i| (i + 1, Vec3::new(i as f32, (i * 5 % 8) as f32, 0.0), true))
            .collect();
        let tree = CreatureTree::build(items, 0, &|_| RoomMask::ALL).unwrap();
        fn axes(tree: &CreatureTree, want: usize) {
            if let CreatureTree::Branch { axis, left, right, .. } = tree {
                assert_eq!(*axis, want);
                axes(left, 1 - want);
                axes(right, 1 - want);
            }
        }
        axes(&tree, 0);
        let CreatureTree::Branch { left, right, .. } = &tree else {
            panic!()
        };
        assert!(matches!(**left, CreatureTree::Branch { axis: 1, .. }));
        assert!(matches!(**right, CreatureTree::Branch { axis: 1, .. }));
    }

    /// `BuildCreatureTreeNode` 0x00685D20: a branch's mask is its children's ORed (`KDCreatureBranch::Set` 0x0067F960,
    /// 0x0067F99D to 0x0067F9D2), a leaf's its creature's room's as the build finds it.
    #[test]
    fn build_creature_tree_node_masks_a_branch_with_its_childrens_rooms() {
        let items: Vec<Member> = vec![
            (1, Vec3::new(0.0, 0.0, 0.0), true),
            (2, Vec3::new(1.0, 1.0, 0.0), true),
            (3, Vec3::new(10.0, 2.0, 0.0), true),
        ];
        let tree = CreatureTree::build(items, 0, &|id| RoomMask(1 << id)).unwrap();
        let CreatureTree::Branch { rooms, left, .. } = &tree else {
            panic!()
        };
        assert_eq!(rooms.0, 0b1110);
        let CreatureTree::Branch { rooms, .. } = &**left else {
            panic!()
        };
        assert_eq!(rooms.0, 0b0110);
    }

    /// `BuildCreatureTreeNode` 0x00685D20: with no two members tied on an axis, every member ends in one leaf, past the
    /// insertion sort's 32 too. (Ties can make the two lists of a child differ: see
    /// `partition_at_gives_the_other_list_its_own_first_nodes_on_a_tie`.)
    #[test]
    fn build_creature_tree_node_leaves_every_member_once() {
        let items: Vec<Member> = (0..40u32)
            .map(|i| (i, Vec3::new(((i * 13) % 40) as f32, ((i * 17) % 40) as f32, 0.0), true))
            .collect();
        let tree = CreatureTree::build(items, 0, &|_| RoomMask::ALL).unwrap();
        assert_eq!(leaf_ids(&tree), (0..40).collect::<Vec<u32>>());
    }

    /// A hand-made tree and where each of its creatures stands.
    struct Laid {
        tree: CreatureTree,
        places: Vec<(u32, Vec3)>,
    }

    /// A leaf of a creature at `at`, alive and active at the build or not.
    fn placed(id: u32, at: Vec3, live: bool) -> Laid {
        Laid {
            tree: CreatureTree::Leaf {
                creature: Some(id),
                live,
            },
            places: vec![(id, at)],
        }
    }

    fn leaf(id: u32, x: f32, y: f32) -> Laid {
        placed(id, Vec3::new(x, y, 0.0), true)
    }

    fn branch(axis: usize, split: f32, rooms: RoomMask, left: Laid, right: Laid) -> Laid {
        let places = left.places.iter().chain(&right.places).copied().collect();
        Laid {
            tree: CreatureTree::Branch {
                axis,
                split,
                rooms,
                left: Box::new(left.tree),
                right: Box::new(right.tree),
            },
            places,
        }
    }

    /// The walk of `tree` whose creatures stand at `places`.
    fn walked_among(
        tree: &CreatureTree,
        places: &[(u32, Vec3)],
        query: RoomMask,
        centre: Vec3,
        radius: f32,
    ) -> Vec<u32> {
        let place = |id: u32| places.iter().find(|p| p.0 == id).map(|p| p.1);
        let mut out = Vec::new();
        tree.walk(&place, query, centre, radius, &mut out);
        out
    }

    fn walked(laid: &Laid, query: RoomMask, centre: Vec3, radius: f32) -> Vec<u32> {
        walked_among(&laid.tree, &laid.places, query, centre, radius)
    }

    /// `SpatialQueryNode` 0x00685B50: a leaf is dropped only when radius² < d² (FCOMPP, TEST AH,1 at 0x00685BD2), so one
    /// on the sphere is taken; the distance is in 3D (0x0045B080), z counting.
    #[test]
    fn spatial_query_node_takes_a_leaf_on_the_sphere() {
        let east = leaf(1, 3.0, 0.0);
        assert_eq!(walked(&east, RoomMask::ALL, Vec3::ZERO, 3.0), [1]);
        assert!(walked(&east, RoomMask::ALL, Vec3::ZERO, 2.9).is_empty());
        let above = placed(2, Vec3::new(0.0, 0.0, 3.0), true);
        assert_eq!(walked(&above, RoomMask::ALL, Vec3::ZERO, 3.0), [2]);
        assert!(walked(&above, RoomMask::ALL, Vec3::ZERO, 2.9).is_empty());
    }

    /// `SpatialQueryNode` 0x00685B50: a leaf whose kept flags are not alive and active (bit 0 set or bit 2 clear,
    /// 0x00685B84 to 0x00685B92) is not taken, however near.
    #[test]
    fn spatial_query_node_passes_a_leaf_not_alive_and_active() {
        let dead = placed(1, Vec3::ZERO, false);
        assert!(walked(&dead, RoomMask::ALL, Vec3::ZERO, 5.0).is_empty());
    }

    /// `SpatialQueryNode` 0x00685B50: a branch whose mask shares no room with the query's (0x0067A400 at 0x00685C10) is
    /// passed by with all under it (0x00685D0B), the centre standing on its members.
    #[test]
    fn spatial_query_node_passes_a_branch_sharing_no_room() {
        let tree = branch(0, 0.0, RoomMask(0b10), leaf(1, 0.0, 0.0), leaf(2, 0.0, 0.0));
        assert!(walked(&tree, RoomMask(0b01), Vec3::ZERO, 5.0).is_empty());
        assert_eq!(walked(&tree, RoomMask(0b11), Vec3::ZERO, 5.0), [1, 2]);
    }

    /// `SpatialQueryNode` 0x00685B50: with the centre past the split (split - centre < 0) the right child (+8) is walked
    /// first, on or before it the left (+4) (FLDZ, FCOMPP, TEST AH,0x41 / JP at 0x00685C71).
    #[test]
    fn spatial_query_node_walks_the_centres_side_first() {
        let tree = branch(0, 0.0, RoomMask::ALL, leaf(1, -1.0, 0.0), leaf(2, 1.0, 0.0));
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(0.5, 0.0, 0.0), 5.0), [2, 1]);
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(0.0, 0.0, 0.0), 5.0), [1, 2]);
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(-0.5, 0.0, 0.0), 5.0), [1, 2]);
    }

    /// `SpatialQueryNode` 0x00685B50: the far child is walked only when gap² is at or below radius² (FCOM, TEST AH,1 at
    /// 0x00685C99): a member wrongly placed on the far side, 0.5 from the centre, is not met past that.
    #[test]
    fn spatial_query_node_walks_the_far_side_only_within_the_radius() {
        let tree = branch(0, 0.0, RoomMask::ALL, leaf(1, 3.5, 0.0), leaf(2, 4.0, 0.0));
        let centre = Vec3::new(3.0, 0.0, 0.0);
        assert_eq!(walked(&tree, RoomMask::ALL, centre, 2.5), [2]);
        assert_eq!(walked(&tree, RoomMask::ALL, centre, 3.0), [2, 1]);
    }

    /// `SpatialQueryNode` 0x00685B50: the gap is on the branch's own axis (`GetSplit` 0x0067A2D0, the axis tested at
    /// 0x00685C41): on y the centre is past the split though on x it is before it.
    #[test]
    fn spatial_query_node_measures_the_gap_on_the_branchs_axis() {
        let tree = branch(1, 0.0, RoomMask::ALL, leaf(1, -5.0, -1.0), leaf(2, -5.0, 1.0));
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(-5.0, 0.5, 0.0), 10.0), [2, 1]);
        let on_x = branch(0, 0.0, RoomMask::ALL, leaf(1, -5.0, -1.0), leaf(2, -5.0, 1.0));
        assert_eq!(walked(&on_x, RoomMask::ALL, Vec3::new(-5.0, 0.5, 0.0), 10.0), [1, 2]);
    }

    /// `SpatialQueryNode` 0x00685B50: members come out as the walk meets them (push_back at 0x00685BE4), the whole near
    /// subtree's before the far one's, each subtree its own centre's side first.
    #[test]
    fn spatial_query_node_gives_the_near_subtree_before_the_far() {
        let inner = branch(1, 0.0, RoomMask::ALL, leaf(1, -1.0, -1.0), leaf(2, -1.0, 1.0));
        let tree = branch(0, 0.0, RoomMask::ALL, inner, leaf(3, 1.0, 0.0));
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::new(-0.5, 0.5, 0.0), 10.0), [2, 1, 3]);
    }

    /// `SpatialQuerySphere` 0x00686F70 squares the radius once (0x00686FBA) and `SpatialQueryNode` 0x00685B50 compares
    /// squares with it: a leaf 1.5 away is within a radius of 2 (2.25 <= 4), as is a split 1.5 away.
    #[test]
    fn spatial_query_node_compares_squares_with_the_squared_radius() {
        assert_eq!(walked(&leaf(1, 1.5, 0.0), RoomMask::ALL, Vec3::ZERO, 2.0), [1]);
        let tree = branch(0, -1.5, RoomMask::ALL, leaf(1, -1.5, 0.0), leaf(2, 0.0, 0.0));
        assert_eq!(walked(&tree, RoomMask::ALL, Vec3::ZERO, 2.0), [2, 1]);
    }

    fn ids(list: &[Member]) -> Vec<u32> {
        list.iter().map(|m| m.0).collect()
    }

    /// `PartitionAt` 0x0067B580: walked in its own order, a member above the split goes right, one below it left
    /// (FCOMP, TEST AH,0x41, JP at 0x0067B5CB).
    #[test]
    fn partition_at_sends_above_the_split_right_and_below_left() {
        let list: Vec<Member> = vec![
            (1, Vec3::new(1.0, 0.0, 0.0), true),
            (2, Vec3::new(7.0, 0.0, 0.0), true),
            (3, Vec3::new(2.0, 0.0, 0.0), true),
            (4, Vec3::new(9.0, 0.0, 0.0), true),
        ];
        let (left, right) = partition_at(&list, 0, 5.0, 4);
        assert_eq!(ids(&left), [1, 3]);
        assert_eq!(ids(&right), [2, 4]);
    }

    /// `PartitionAt` 0x0067B580: a member equal to the split goes left (C3 set, PF clear, no jump at 0x0067B5D2).
    #[test]
    fn partition_at_sends_a_member_on_the_split_left() {
        let list: Vec<Member> = vec![(1, Vec3::new(5.0, 0.0, 0.0), true), (2, Vec3::new(6.0, 0.0, 0.0), true)];
        let (left, right) = partition_at(&list, 0, 5.0, 2);
        assert_eq!(ids(&left), [1]);
        assert_eq!(ids(&right), [2]);
    }

    /// `PartitionAt` 0x0067B580: once `limit` have gone left the walk stops (0x0067B5BD), and every member not yet walked
    /// goes right as it stands, even one below the split (0x0067B61C to 0x0067B63A).
    #[test]
    fn partition_at_stops_at_the_limit_and_sends_the_rest_right() {
        let list: Vec<Member> = vec![
            (1, Vec3::new(1.0, 0.0, 0.0), true),
            (2, Vec3::new(8.0, 0.0, 0.0), true),
            (3, Vec3::new(2.0, 0.0, 0.0), true),
            (4, Vec3::new(3.0, 0.0, 0.0), true),
            (5, Vec3::new(9.0, 0.0, 0.0), true),
        ];
        let (left, right) = partition_at(&list, 0, 5.0, 2);
        assert_eq!(ids(&left), [1, 3]);
        assert_eq!(ids(&right), [2, 4, 5]);
    }

    /// `PartitionAt` 0x0067B580: each list is appended at its tail (0x0067B5DB, 0x0067B5F7), so the members keep their
    /// input order within each, whatever their coordinates.
    #[test]
    fn partition_at_keeps_the_input_order_in_each_list() {
        let list: Vec<Member> = vec![
            (1, Vec3::new(4.0, 0.0, 0.0), true),
            (2, Vec3::new(9.0, 0.0, 0.0), true),
            (3, Vec3::new(0.0, 0.0, 0.0), true),
            (4, Vec3::new(6.0, 0.0, 0.0), true),
            (5, Vec3::new(2.0, 0.0, 0.0), true),
        ];
        let (left, right) = partition_at(&list, 0, 5.0, 5);
        assert_eq!(ids(&left), [1, 3, 5]);
        assert_eq!(ids(&right), [2, 4]);
    }

    /// `PartitionAt` 0x0067B580: axis 0 compares x (+0x120) and axis 1 compares y (+0x124) (JNZ at 0x0067B5A8).
    #[test]
    fn partition_at_compares_the_given_axis() {
        let list: Vec<Member> = vec![(1, Vec3::new(1.0, 9.0, 0.0), true), (2, Vec3::new(9.0, 1.0, 0.0), true)];
        let (left, right) = partition_at(&list, 0, 5.0, 2);
        assert_eq!((ids(&left), ids(&right)), (vec![1], vec![2]));
        let (left, right) = partition_at(&list, 1, 5.0, 2);
        assert_eq!((ids(&left), ids(&right)), (vec![2], vec![1]));
    }

    /// `PartitionAt` 0x0067B580: the two lists hold every member exactly once, the right's count being the total less the
    /// left's (0x0067B634 to 0x0067B63A), the limit stopping the walk or not.
    #[test]
    fn partition_at_keeps_every_member_once() {
        let list: Vec<Member> = (0..6)
            .map(|i| (i, Vec3::new((i * 3 % 7) as f32, 0.0, 0.0), true))
            .collect();
        for limit in 1..=6 {
            let (left, right) = partition_at(&list, 0, 3.0, limit);
            assert_eq!(left.len() + right.len(), list.len());
            let mut all = [ids(&left), ids(&right)].concat();
            all.sort_unstable();
            assert_eq!(all, [0, 1, 2, 3, 4, 5]);
        }
    }

    /// `World_Update` (0x0064B010) rebuilds the controlled creature's area alone (`CCArea::RebuildCreatureTree` 0x00686C10, gated
    /// at 0x00686C31): a creature in another area gets no tree, and that area keeps the tree it was last built with.
    #[test]
    fn rebuild_creature_tree_builds_the_controlled_creatures_area_alone() {
        /// Fixture: an area id other than the hero's.
        const OTHER_AREA: u32 = 1000;
        /// Fixture: where the two creatures stand, each in its own area.
        const SPOT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        /// Fixture: a query radius that takes in the spot alone.
        const REACH: f32 = 5.0;
        /// Fixture: a place far from the spot, beyond the reach.
        const AWAY: Vec3 = Vec3::new(40.0, 0.0, 0.0);
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_in_an_area(&mut w);
        let near = w.add(ObjectType::Creature, "n", "n", here, SPOT);
        let far = w.add(ObjectType::Creature, "f", "f", OTHER_AREA, SPOT);
        for c in [near, far] {
            w.get_mut(c).unwrap().active = true;
        }
        rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
        assert!(creatures_near(&w, here, RoomMask::ALL, SPOT, REACH).contains(&near));
        assert!(creatures_near(&w, OTHER_AREA, RoomMask::ALL, SPOT, REACH).is_empty());
        // The hero goes to the other area: its tree is built, and the first area's is kept as it was built, its leaves'
        // flags those of that build (the creature made inactive since is still met) and each measured where it stands.
        w.put_in_area(hero, OTHER_AREA);
        w.get_mut(near).unwrap().active = false;
        rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
        assert!(creatures_near(&w, OTHER_AREA, RoomMask::ALL, SPOT, REACH).contains(&far));
        assert!(
            creatures_near(&w, here, RoomMask::ALL, SPOT, REACH).contains(&near),
            "the old area's tree is kept"
        );
        w.get_mut(near).unwrap().position = AWAY;
        assert!(
            !creatures_near(&w, here, RoomMask::ALL, SPOT, REACH).contains(&near),
            "measured where it stands"
        );
    }

    /// `CCArea::RebuildCreatureTree` (0x00686C10): members are taken in the order they joined the area, and the sorts keep that
    /// order for a tie (0x00686D3D): two creatures at one place go in their join order, not their ids'.
    #[test]
    fn rebuild_creature_tree_keeps_the_join_order_for_ties() {
        /// Fixture: an area id other than the hero's, where the first creature waits before it joins.
        const ELSEWHERE: u32 = 1000;
        /// Fixture: the one place both creatures stand at, a tie on every axis.
        const SPOT: Vec3 = Vec3::new(1.0, 0.0, 0.0);
        /// Fixture: a query radius that takes in the spot alone.
        const REACH: f32 = 5.0;
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_in_an_area(&mut w);
        let first_id = w.add(ObjectType::Creature, "a", "a", ELSEWHERE, SPOT);
        let second_id = w.add(ObjectType::Creature, "b", "b", here, SPOT);
        w.put_in_area(first_id, here);
        /// Fixture: the hero's place, far from the two so the tree's split puts them alone on one side.
        const HERO_AWAY: Vec3 = Vec3::new(100.0, 0.0, 0.0);
        w.get_mut(hero).unwrap().position = HERO_AWAY;
        for c in [first_id, second_id] {
            w.get_mut(c).unwrap().active = true;
        }
        rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask::ALL);
        let by_join = CreatureTree::build(vec![(second_id, SPOT, true), (first_id, SPOT, true)], 0, &|_| {
            RoomMask::ALL
        })
        .unwrap();
        let expected = walked_among(
            &by_join,
            &[(first_id, SPOT), (second_id, SPOT)],
            RoomMask::ALL,
            SPOT,
            REACH,
        );
        let met: Vec<u32> = creatures_near(&w, here, RoomMask::ALL, SPOT, REACH)
            .into_iter()
            .filter(|c| [first_id, second_id].contains(c))
            .collect();
        assert_eq!(met, expected);
    }

    /// `CCArea::RebuildCreatureTree` (0x00686C10) clears the root first (0x00686C23) and builds anew: a creature that moved
    /// since the last rebuild is met where it stands now, not where the old tree had it.
    #[test]
    fn rebuild_creature_tree_builds_from_scratch() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        assert!(met(&w, here, c));
        w.get_mut(c).unwrap().position = Vec3::new(40.0, 0.0, 0.0);
        rebuild(&mut w);
        assert!(!met(&w, here, c), "the old place is not kept");
        assert!(creatures_near(&w, here, RoomMask::ALL, Vec3::new(40.0, 0.0, 0.0), 5.0).contains(&c));
    }

    /// The members are the area's creatures alone: `GetCreatureById` (0x005D58C0) is null for any other object, which the
    /// rebuild passes by (0x00686CDA): an item standing at the spot is never met.
    #[test]
    fn rebuild_creature_tree_takes_creatures_alone() {
        let (mut w, here, c) = one_node();
        let item = w.add(ObjectType::Item, "i", "i", here, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(item).unwrap().active = true;
        rebuild(&mut w);
        let met = creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0);
        assert!(met.contains(&c));
        assert!(!met.contains(&item));
    }

    /// A creature in no room (+0x41C null, 0x00686CDE) is left out of the tree, though alive, active and within the radius.
    #[test]
    fn rebuild_creature_tree_leaves_out_a_creature_in_no_room() {
        let (mut w, here, c) = one_node();
        rebuild_creature_trees(&mut w, &|_: &World, a: u32, _: u32| a != c, &|_, _| RoomMask::ALL);
        assert!(!met(&w, here, c));
    }

    /// With no creature to build the root stays null (0x00686C23, the build skipped at 0x00686DA4): the area's query meets
    /// no one, the tree of the rebuild before notwithstanding.
    #[test]
    fn rebuild_creature_tree_leaves_no_tree_with_no_creature() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        assert!(met(&w, here, c));
        rebuild_creature_trees(&mut w, &|_, _, _| false, &|_, _| RoomMask::ALL);
        assert!(creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0).is_empty());
    }

    /// A dead or inactive creature in a room is built in (0x00686CFC: every creature with a room gets a node; only the
    /// query passes its leaf by), so it shapes the splits and with them the walk's order of the others: with a third
    /// creature at x 10 the root's split is at x 2 and the two live ones come in their y order, without it the split is at
    /// x 0 and the one past it comes first.
    #[test]
    fn rebuild_creature_tree_builds_in_the_dead_and_inactive() {
        /// The walk's order of the two live creatures, the third made dead, inactive or roomless by `set`.
        fn order(set: &dyn Fn(&mut World, u32), roomless: bool) -> Vec<u32> {
            let mut w = World::default();
            let hero = w.hero();
            let here = hero_in_an_area(&mut w);
            let first = w.add(ObjectType::Creature, "a", "a", here, Vec3::new(0.0, 0.0, 0.0));
            let second = w.add(ObjectType::Creature, "b", "b", here, Vec3::new(2.0, 0.0, 0.0));
            let third = w.add(ObjectType::Creature, "d", "d", here, Vec3::new(10.0, 0.0, 0.0));
            for c in [first, second, third] {
                w.get_mut(c).unwrap().active = true;
                w.set_dead_for_test(c, false);
            }
            set(&mut w, third);
            // The hero has no room here, so the tree is the three's alone.
            rebuild_creature_trees(
                &mut w,
                &|_: &World, a: u32, _: u32| a != hero && !(roomless && a == third),
                &|_, _| RoomMask::ALL,
            );
            let met = creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.5, 0.0, 0.0), 5.0);
            assert!(!met.contains(&third));
            assert_eq!(met.len(), 2);
            if met[0] == first { vec![0, 1] } else { vec![1, 0] }
        }
        assert_eq!(
            order(&|w, d| w.set_dead_for_test(d, true), false),
            [0, 1],
            "dead: built in"
        );
        assert_eq!(
            order(&|w, d| w.get_mut(d).unwrap().active = false, false),
            [0, 1],
            "inactive: built in"
        );
        assert_eq!(order(&|_, _| {}, true), [1, 0], "in no room: left out");
    }

    /// The root is built on axis 0, x (`BuildCreatureTreeNode` 0x00685D20 called with ylist +0x588, xlist +0x598 and 0, at
    /// 0x00686F3E-0x00686F4F): of a creature at (0, 2) and one at (2, 0), the root splits at x 0 and a query at (1.5, 1.8)
    /// meets the one past it, at x 2, first; a root on y would meet the other first.
    #[test]
    fn rebuild_creature_tree_builds_the_root_on_x() {
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_in_an_area(&mut w);
        let up = w.add(ObjectType::Creature, "a", "a", here, Vec3::new(0.0, 2.0, 0.0));
        let east = w.add(ObjectType::Creature, "b", "b", here, Vec3::new(2.0, 0.0, 0.0));
        for c in [up, east] {
            w.get_mut(c).unwrap().active = true;
            w.set_dead_for_test(c, false);
        }
        rebuild_creature_trees(&mut w, &|_: &World, a: u32, _: u32| a != hero, &|_, _| RoomMask::ALL);
        assert_eq!(
            creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.5, 1.8, 0.0), 5.0),
            vec![east, up]
        );
    }

    /// `CCArea::SpatialQuerySphere` (0x00686F70) empties its result (+0x5A8, `_Tidy` 0x00682690) before each walk: a second
    /// query far from the first hands back none of what the first met.
    #[test]
    fn spatial_query_sphere_returns_each_querys_own() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        assert!(met(&w, here, c));
        assert!(!creatures_near(&w, here, RoomMask::ALL, Vec3::new(50.0, 0.0, 0.0), 5.0).contains(&c));
    }

    /// An area with no tree (root +0x584 null, 0x00686F8D) meets no one, though a creature stands at the centre.
    #[test]
    fn spatial_query_sphere_meets_no_one_with_no_tree() {
        let (w, here, _) = one_node();
        assert!(creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0).is_empty());
    }

    /// The result is `SpatialQueryNode` 0x00685B50's walk from the root (0x00686FD1), in its order, the nearer side of the
    /// split first: of creatures at x 0 and x 4 (split at x 0), a centre at x -1 meets the first first, one at x 3.5 the
    /// second first.
    #[test]
    fn spatial_query_sphere_hands_back_the_walks_order() {
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_in_an_area(&mut w);
        let a = w.add(ObjectType::Creature, "a", "a", here, Vec3::new(0.0, 0.0, 0.0));
        let b = w.add(ObjectType::Creature, "b", "b", here, Vec3::new(4.0, 0.0, 0.0));
        for c in [a, b] {
            w.get_mut(c).unwrap().active = true;
            w.set_dead_for_test(c, false);
        }
        rebuild_creature_trees(&mut w, &|_: &World, x: u32, _: u32| x != hero, &|_, _| RoomMask::ALL);
        assert_eq!(
            creatures_near(&w, here, RoomMask::ALL, Vec3::new(-1.0, 0.0, 0.0), 10.0),
            [a, b]
        );
        assert_eq!(
            creatures_near(&w, here, RoomMask::ALL, Vec3::new(3.5, 0.0, 0.0), 10.0),
            [b, a]
        );
    }

    /// The query's room mask is passed to the walk (0x00686FC8-0x00686FD1): a mask sharing no room with the tree's meets
    /// no one, one sharing a room meets as before.
    #[test]
    fn spatial_query_sphere_passes_the_query_mask() {
        let (mut w, here, c) = one_node();
        rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| RoomMask(1));
        let at = Vec3::new(1.0, 0.0, 0.0);
        assert!(creatures_near(&w, here, RoomMask(2), at, 5.0).is_empty());
        assert!(creatures_near(&w, here, RoomMask(1), at, 5.0).contains(&c));
    }

    /// The radius is squared once (0x00686FBA) and the walk compares squares with it inclusively: a creature exactly 2
    /// from the centre is met with a radius of 2, not with one just under.
    #[test]
    fn spatial_query_sphere_takes_one_at_the_radius() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        let centre = Vec3::new(3.0, 0.0, 0.0);
        assert!(creatures_near(&w, here, RoomMask::ALL, centre, 2.0).contains(&c));
        assert!(!creatures_near(&w, here, RoomMask::ALL, centre, 1.9).contains(&c));
    }

    /// One creature in the hero's area, alive and active, standing well away from the hero. Returns the world, the area
    /// and the creature.
    fn one_node() -> (World, u32, u32) {
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_in_an_area(&mut w);
        w.get_mut(hero).unwrap().position = Vec3::new(100.0, 0.0, 0.0);
        let c = w.add(ObjectType::Creature, "c", "c", here, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(c).unwrap().active = true;
        w.set_dead_for_test(c, false);
        (w, here, c)
    }

    /// Whether the area's sphere query, 5 m about (1, 0, 0), meets `c`.
    fn met(w: &World, here: u32, c: u32) -> bool {
        creatures_near(w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0).contains(&c)
    }

    fn rebuild(w: &mut World) {
        rebuild_creature_trees(w, &|_, _, _| true, &|_, _| RoomMask::ALL);
    }

    /// `KDCreatureNode::SetCreature` (0x0067A2F0) keeps its creature (+0x4, 0x0067A303): the query hands back that one.
    #[test]
    fn kd_creature_node_set_creature_keeps_the_creature() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        assert_eq!(
            creatures_near(&w, here, RoomMask::ALL, Vec3::new(1.0, 0.0, 0.0), 5.0),
            vec![c]
        );
    }

    /// A creature `IsDead` answers 1 for at the rebuild has bit 0 (0x0067A317), which the query leaves out (0x00685B84),
    /// within the radius, until the next rebuild, a revive before it notwithstanding.
    #[test]
    fn kd_creature_node_set_creature_a_dead_creature_is_left_out() {
        let (mut w, here, c) = one_node();
        w.set_dead_for_test(c, true);
        rebuild(&mut w);
        assert!(!met(&w, here, c));
        w.set_dead_for_test(c, false);
        assert!(!met(&w, here, c), "revived since the rebuild: still left out");
    }

    /// Bit 2 is set only for a creature active (slot 0x6C on +0x70) at the rebuild (0x0067A329); the query takes a leaf
    /// with it alone (0x00685B8F), so an inactive creature, alive and within the radius, is left out.
    #[test]
    fn kd_creature_node_set_creature_an_inactive_creature_is_left_out() {
        let (mut w, here, c) = one_node();
        w.get_mut(c).unwrap().active = false;
        rebuild(&mut w);
        assert!(!met(&w, here, c));
    }

    /// The flags start from nothing at each set (+0x8 cleared, 0x0067A2FA): one dead and inactive at a rebuild, alive and
    /// active at the next, is taken again.
    #[test]
    fn kd_creature_node_set_creature_flags_start_afresh_each_rebuild() {
        let (mut w, here, c) = one_node();
        w.set_dead_for_test(c, true);
        w.get_mut(c).unwrap().active = false;
        rebuild(&mut w);
        assert!(!met(&w, here, c));
        w.set_dead_for_test(c, false);
        w.get_mut(c).unwrap().active = true;
        rebuild(&mut w);
        assert!(met(&w, here, c));
    }

    /// The flags are read at the set, the rebuild, not at the query: a creature killed or deactivated after it is still
    /// met until the next rebuild, which leaves it out.
    #[test]
    fn kd_creature_node_set_creature_flags_are_the_rebuilds_not_the_querys() {
        let (mut w, here, c) = one_node();
        rebuild(&mut w);
        w.set_dead_for_test(c, true);
        assert!(met(&w, here, c), "died since the rebuild: still met");
        rebuild(&mut w);
        assert!(!met(&w, here, c));
        w.set_dead_for_test(c, false);
        rebuild(&mut w);
        w.get_mut(c).unwrap().active = false;
        assert!(met(&w, here, c), "deactivated since the rebuild: still met");
        rebuild(&mut w);
        assert!(!met(&w, here, c));
    }

    /// Four creatures in the hero's area, two near the origin and two ten metres up x, the hero left out of the tree (in
    /// no room): the root's split on x (the middle of 0 and 11) puts each pair alone under its own branch. Returns the
    /// world, the area, the near pair and the far pair.
    fn two_pairs() -> (World, u32, [u32; 2], [u32; 2]) {
        let mut w = World::default();
        let here = hero_in_an_area(&mut w);
        let mut at = |place: Vec3| {
            let c = w.add(ObjectType::Creature, "c", "c", here, place);
            w.get_mut(c).unwrap().active = true;
            c
        };
        let near = [at(Vec3::new(0.0, 0.0, 0.0)), at(Vec3::new(1.0, 1.0, 0.0))];
        let far = [at(Vec3::new(10.0, 0.0, 0.0)), at(Vec3::new(11.0, 1.0, 0.0))];
        (w, here, near, far)
    }

    /// Fixture: the middle of the four of [`two_pairs`], and a reach over them all.
    const AMID: Vec3 = Vec3::new(5.0, 0.0, 0.0);
    const OVER_ALL: f32 = 100.0;

    /// The tree of [`two_pairs`] rebuilt with each creature's room's mask from `rooms`, every creature but the hero in a room.
    fn rebuilt(w: &mut World, rooms: &dyn Fn(u32) -> RoomMask) {
        let hero = w.hero();
        rebuild_creature_trees(w, &move |_, id, _| id != hero, &|_, id| rooms(id));
    }

    /// The creatures a query made with `query` meets, sorted.
    fn met_with(w: &World, here: u32, query: RoomMask) -> Vec<u32> {
        let mut met = creatures_near(w, here, query, AMID, OVER_ALL);
        met.sort_unstable();
        met
    }

    /// `KDCreatureBranch::GetNodeMasks` (0x0067E420): a branch's mask is its own (0x0067E445), which holds the rooms of
    /// all under it, so the root lets through a query that shares a room with one creature two levels down alone, and the
    /// walk reaches that creature's branch.
    #[test]
    fn get_node_masks_a_branch_hands_up_the_rooms_of_every_creature_under_it() {
        let (mut w, here, near, far) = two_pairs();
        // Each creature in a room of its own that sees itself alone.
        let all = [near[0], near[1], far[0], far[1]];
        let own = move |id: u32| RoomMask::from_index(all.iter().position(|&c| c == id).map_or(-1, |i| i as i32));
        rebuilt(&mut w, &own);
        let met = met_with(&w, here, own(far[1]));
        assert!(
            met.contains(&far[1]),
            "the root holds the room of a leaf under its right branch"
        );
        assert!(!met.contains(&near[0]) && !met.contains(&near[1]));
    }

    /// GetNodeMasks: a leaf's mask is its creature's room's (+0x41C, the room's +0x278, 0x0067E4AA), so a branch holds
    /// the rooms seen from its creatures' rooms: a query sharing none of them passes the branch and both its leaves by,
    /// and one sharing a room with either leaf goes into it.
    #[test]
    fn get_node_masks_a_leaf_gives_its_creatures_rooms_mask() {
        let (mut w, here, near, far) = two_pairs();
        let (hall, cellar, attic) = (
            RoomMask::from_index(0),
            RoomMask::from_index(1),
            RoomMask::from_index(2),
        );
        rebuilt(&mut w, &move |id| if near.contains(&id) { hall } else { cellar });
        assert_eq!(met_with(&w, here, hall), near);
        assert_eq!(met_with(&w, here, cellar), far);
        assert!(met_with(&w, here, attic).is_empty());
        assert_eq!(met_with(&w, here, RoomMask(hall.0 | cellar.0)).len(), 4);
    }

    /// GetNodeMasks: a creature in no room (+0x41C null, 0x0067E499) gives an all-zero mask, so a branch over such leaves
    /// alone holds no room and is passed by whatever the query's mask.
    #[test]
    fn get_node_masks_a_creature_in_no_room_gives_no_room() {
        let (mut w, here, near, _) = two_pairs();
        rebuilt(&mut w, &move |id| {
            if near.contains(&id) {
                RoomMask::ALL
            } else {
                RoomMask::default()
            }
        });
        assert_eq!(met_with(&w, here, RoomMask::ALL), near);
    }

    /// GetNodeMasks reads the creature's room when it is asked, at the build (`KDCreatureBranch::Set` 0x0067F960), and the
    /// branch keeps it: a pair whose room changes after the rebuild is still passed by, or met, by the room it had, until
    /// the next rebuild.
    #[test]
    fn get_node_masks_reads_the_rooms_as_they_are_at_the_build() {
        let (mut w, here, near, far) = two_pairs();
        let (hall, cellar) = (RoomMask::from_index(0), RoomMask::from_index(1));
        rebuilt(&mut w, &move |id| if near.contains(&id) { hall } else { cellar });
        // The far pair walks into the hall: no rebuild yet, so the tree still has it in the cellar.
        assert_eq!(met_with(&w, here, hall), near);
        assert_eq!(met_with(&w, here, cellar), far);
        rebuilt(&mut w, &move |_| hall);
        assert_eq!(met_with(&w, here, hall).len(), 4);
        assert!(met_with(&w, here, cellar).is_empty());
    }

    /// `KDCreatureBranch::Set` (0x0067F960) keeps the children, axis and split it is given (+0x4, +0x8, +0x10, +0xC): a walk
    /// over all reaches the four creatures, and one about the near pair with a short reach is kept to its side by the split.
    #[test]
    fn kd_creature_branch_set_keeps_its_children_axis_and_split() {
        let (mut w, here, near, far) = two_pairs();
        rebuilt(&mut w, &|_| RoomMask::ALL);
        let mut all = [near[0], near[1], far[0], far[1]];
        all.sort_unstable();
        assert_eq!(met_with(&w, here, RoomMask::ALL), all);
        let mut met = creatures_near(&w, here, RoomMask::ALL, Vec3::ZERO, 2.0);
        met.sort_unstable();
        let mut expected = near;
        expected.sort_unstable();
        assert_eq!(met, expected);
    }

    /// Set ORs both children's rooms-seen masks into the branch's (0x0067F99D-0x0067F9D2): with the near pair's two leaves in
    /// two rooms, a query seeing either room alone enters their branch (and meets both, a leaf having no room test of the
    /// walk's), while a query seeing neither passes it by.
    #[test]
    fn kd_creature_branch_set_takes_the_union_of_both_childrens_rooms() {
        let (mut w, here, near, far) = two_pairs();
        let (hall, cellar, attic) = (
            RoomMask::from_index(0),
            RoomMask::from_index(1),
            RoomMask::from_index(2),
        );
        rebuilt(&mut w, &move |id| {
            if id == near[0] {
                hall
            } else if id == near[1] {
                cellar
            } else {
                attic
            }
        });
        let mut expected = near;
        expected.sort_unstable();
        assert_eq!(met_with(&w, here, hall), expected);
        assert_eq!(met_with(&w, here, cellar), expected);
        let mut expected = far;
        expected.sort_unstable();
        assert_eq!(met_with(&w, here, attic), expected);
    }

    /// A child branch hands up its own mask (GetNodeMasks 0x0067E445) for Set to OR in, so the root holds the room of a leaf
    /// two levels down: a query seeing only that room goes through the root to that leaf's branch and passes the other by;
    /// a query seeing no creature's room is passed by at the root.
    #[test]
    fn kd_creature_branch_set_holds_the_rooms_of_every_creature_under_it() {
        let (mut w, here, near, far) = two_pairs();
        let all = [near[0], near[1], far[0], far[1]];
        let own = move |id: u32| RoomMask::from_index(all.iter().position(|&c| c == id).map_or(-1, |i| i as i32));
        rebuilt(&mut w, &own);
        let mut expected = far;
        expected.sort_unstable();
        assert_eq!(met_with(&w, here, own(far[1])), expected);
        assert!(met_with(&w, here, RoomMask::from_index(4)).is_empty());
    }

    /// Creatures at `places`, joining the hero's area in that order, the tree rebuilt without the hero (in no room), and the
    /// walk from far below on x and y with a reach over all: every branch takes its left side first, so the walk meets the
    /// leaves left to right. Returns the creatures in `places`' order and the walk's.
    fn walked_from_below(places: &[Vec3]) -> (Vec<u32>, Vec<u32>) {
        let mut w = World::default();
        let hero = w.hero();
        let here = hero_in_an_area(&mut w);
        let ids: Vec<u32> = places
            .iter()
            .map(|&at| {
                let c = w.add(ObjectType::Creature, "c", "c", here, at);
                w.get_mut(c).unwrap().active = true;
                c
            })
            .collect();
        rebuild_creature_trees(&mut w, &move |_, id, _| id != hero, &|_, _| RoomMask::ALL);
        let met = creatures_near(&w, here, RoomMask::ALL, Vec3::new(-100.0, -100.0, 0.0), 1000.0);
        (ids, met)
    }

    /// `KDCreatureNode::LinkSorted` (0x0067A270) with axis 0 links the nodes in x order (+0x10, 0x0067A290): the root splits on
    /// that order, the lowest x left, whatever the join order and the y order (here the reverse of both).
    #[test]
    fn link_sorted_axis_0_links_in_x_order() {
        let (ids, met) = walked_from_below(&[Vec3::new(5.0, 0.0, 0.0), Vec3::new(1.0, 9.0, 0.0)]);
        assert_eq!(met, [ids[1], ids[0]]);
    }

    /// `LinkSorted` (0x0067A270) with a nonzero axis links the nodes in y order (+0xC, 0x0067A2B0): under an x split, the
    /// branch on y puts the lowest y left. A (0, 10) and B (1, 0) go left of C (100, 5) on x; on y, B before A.
    #[test]
    fn link_sorted_axis_1_links_in_y_order() {
        let (ids, met) = walked_from_below(&[
            Vec3::new(100.0, 5.0, 0.0),
            Vec3::new(0.0, 10.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        ]);
        let (c, a, b) = (ids[0], ids[1], ids[2]);
        assert_eq!(met, [b, a, c]);
    }

    /// The chain ends at the array's last node (`LinkSorted` 0x0067A270 runs to count - 1, 0x0067A277): every node is in
    /// the order once and the last in x is met last.
    #[test]
    fn link_sorted_the_chain_ends_at_the_last_node() {
        let (ids, met) = walked_from_below(&[
            Vec3::new(3.0, 3.0, 0.0),
            Vec3::new(2.0, 2.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
        ]);
        assert_eq!(met, [ids[2], ids[1], ids[0]]);
    }

    /// One node gets no link (`LinkSorted` 0x0067A270, JBE at 0x0067A283): the tree is that one creature.
    #[test]
    fn link_sorted_one_node_is_the_tree() {
        let (ids, met) = walked_from_below(&[Vec3::new(1.0, 2.0, 0.0)]);
        assert_eq!(met, ids);
    }

    /// Linking one axis leaves the other's link alone (`LinkSorted` 0x0067A270: axis 0 writes +0x10 alone, any other +0xC):
    /// after an x split then a y split, the next x split still takes the x order. P (2, 0), Q (0, 1), R (1, 100) left of
    /// S (100, 50) on x; on y P and Q below R; on x again Q before P, though P comes first on y.
    #[test]
    fn link_sorted_each_axis_keeps_its_own_order() {
        let (ids, met) = walked_from_below(&[
            Vec3::new(100.0, 50.0, 0.0),
            Vec3::new(1.0, 100.0, 0.0),
            Vec3::new(2.0, 0.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
        ]);
        let (s, r, p, q) = (ids[0], ids[1], ids[2], ids[3]);
        assert_eq!(met, [q, p, r, s]);
    }
}
