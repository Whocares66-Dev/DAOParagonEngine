//! Keep the spatial walk in X order as objects move.

use crate::world::World;
use crate::world::state::object::place::Place;
use crate::world::state::object_table::Objects;

pub(super) fn x_lookup(ecs: &bevy_ecs::world::World) -> impl Fn(u32) -> Option<f32> + Copy + '_ {
    let objects = ecs.resource::<Objects>();
    move |id| ecs.get::<Place>(objects.entity(id)?).map(|place| place.position.x)
}

/// The x list carried to the objects' current places, as `CCArea::ResortObjectByX` (0x0067F660) carries one moved
/// object: each entry, in list order, moved toward the front past every neighbour whose x is strictly beyond its own,
/// stopping at the first that is not (an equal x, the two zeros, a NaN on either side) or that no object answers. An
/// id no object answers keeps its place. An entry moved toward the back is carried by the entries it should follow
/// moving past it, which for one object's move is the exe's own carry; with several moved in a frame the exe's order
/// is that of their moves, which a frame's pass cannot know.
pub(super) fn carry_by_x(ids: &mut [u32], x_of: impl Fn(u32) -> Option<f32>) {
    for i in 1..ids.len() {
        let Some(x) = x_of(ids[i]) else {
            continue;
        };
        let mut at = i;
        while at > 0 && x_of(ids[at - 1]).is_some_and(|before| before > x) {
            ids.swap(at - 1, at);
            at -= 1;
        }
    }
}

impl World {
    /// The area's objects in ascending x (+0x690), carried to where each stands now: the list the searches walk outward
    /// from a point (GetNearestObject, the objects in a shape), an area being made current, and the effects applied
    /// over an area. Of equal x, the one that entered later comes first; one moved onto another's x stays on the side
    /// it came from.
    pub fn objects_by_x(&self, area: u32) -> Vec<u32> {
        let Some(a) = self.area_objects().0.get(&area) else {
            return Vec::new();
        };
        let mut ids = a.by_x.clone();
        carry_by_x(&mut ids, x_lookup(self.ecs()));
        ids
    }

    /// Each area's x list carried to its objects' places as they stand, once a frame (the exe carries one object at
    /// each of its moves), so that an object later moved onto another's x is compared from where it was here.
    pub fn carry_areas_by_x(&mut self) {
        // The lists are taken out for the pass, so the objects' places are read where they stand.
        let mut areas = std::mem::take(&mut self.area_objects_mut().0);
        let x_of = x_lookup(self.ecs());
        for a in areas.values_mut() {
            carry_by_x(&mut a.by_x, x_of);
        }
        self.area_objects_mut().0 = areas;
    }
}

#[cfg(test)]
mod tests {
    use super::carry_by_x;

    /// ResortObjectByX (0x0067F660) moves past strictly smaller or larger neighbors only.
    #[test]
    fn the_frame_carry_keeps_equal_x_entries_in_their_previous_order() {
        let positions = [1.0, 0.0, 1.0, -1.0];
        let mut ids = [1, 2, 0, 3];
        for _ in 0..2 {
            carry_by_x(&mut ids, |id| Some(positions[id as usize]));
            assert_eq!(ids, [3, 1, 2, 0]);
        }
    }

    /// ResortObjectByX (0x0067F660) stops at the next neighbor if it cannot be looked up
    /// or its x is not strictly smaller. In each row the first object moved right.
    #[test]
    fn a_moving_object_stops_at_equal_unordered_or_missing_neighbors() {
        let cases = [
            [Some(0.0), Some(-0.0), Some(1.0)],
            [Some(2.0), Some(f32::NAN), Some(1.0)],
            [Some(2.0), None, Some(1.0)],
        ];
        let orders = cases.map(|positions| {
            let mut ids = [0, 1, 2];
            carry_by_x(&mut ids, |id: u32| positions[id as usize]);
            ids
        });
        assert_eq!(orders, [[0, 1, 2]; 3]);
    }

    /// The area's spatial queries must still see every id exactly once on a sparse frame.
    /// Within a contiguous run of known positions, ResortObjectByX (0x0067F660) orders by x.
    #[test]
    fn carrying_a_sparse_area_keeps_every_id() {
        let mut ids: Vec<u32> = (0..32).collect();
        let x_of = |id: u32| (!id.is_multiple_of(3)).then_some((31 - id) as f32);
        carry_by_x(&mut ids, x_of);
        for run in ids.split(|&id| x_of(id).is_none()) {
            assert!(run.iter().copied().map(x_of).is_sorted(), "unordered run {run:?}");
        }
        let missing: Vec<_> = ids.iter().copied().filter(|&id| x_of(id).is_none()).collect();
        assert_eq!(missing, [0, 3, 6, 9, 12, 15, 18, 21, 24, 27, 30]);
        ids.sort_unstable();
        assert_eq!(ids, (0..32).collect::<Vec<_>>());
    }

    /// A failed `add_store` (missing `.utm` template) spends its ID cleanly without leaving dangling entries in
    /// `TagIndex`, `VisibleOrder`, or the area's spatial/static lists.
    #[test]
    fn failed_store_template_leaves_no_dangling_id_in_indices_or_area_lists() {
        use crate::math::Vec3;
        use crate::world::World;
        use crate::world::area::add_store;
        use crate::world::state::object::ObjectType;

        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c1 = world.add(ObjectType::Creature, "c1", "", area, Vec3::new(10.0, 0.0, 0.0));
        let c2 = world.add(ObjectType::Creature, "c2", "", area, Vec3::new(2.0, 0.0, 0.0));

        let missing = add_store(
            &mut world,
            area,
            "missing_store",
            "missing_store",
            Vec3::new(5.0, 0.0, 0.0),
            true,
            None,
            |_| {},
        );
        assert!(missing.is_none());
        assert!(world.tagged("missing_store").is_empty());
        assert!(world.visible_order().iter().all(|&id| world.get(id).is_some()));
        assert!(world.area_lists(area).unwrap().statics().is_empty());
        world.carry_areas_by_x();
        assert_eq!(world.objects_by_x(area), [c2, c1]);
    }
}
