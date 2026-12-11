//! Keep the spatial walk in X order as objects move.

use crate::world::World;
use crate::world::state::object::place::Place;
use crate::world::state::object_table::Objects;

pub(super) fn x_lookup(ecs: &bevy_ecs::world::World) -> impl Fn(u32) -> Option<f32> + Copy + '_ {
    let objects = ecs.resource::<Objects>();
    move |id| ecs.get::<Place>(objects.entity(id)?).map(|place| place.position.x)
}

/// The x list carried to the objects' current places: each entry moved past every neighbour whose x is strictly beyond
/// its own, an equal x never passed (`ResortObjectByX` 0x0067F660, one object's move; a stable sort by x gives the same
/// order when one object moved). An id no object answers keeps its place.
pub(super) fn carry_by_x(ids: &mut [u32], x_of: impl Fn(u32) -> Option<f32>) {
    // The owned read usually follows the frame's carry. Skip the sort if the positions still agree with it.
    if ids.iter().copied().map(&x_of).is_sorted_by(|a, b| match (a, b) {
        (Some(a), Some(b)) => a.total_cmp(b).is_le(),
        (_, None) => true,
        (None, Some(_)) => false,
    }) {
        return;
    }
    ids.sort_by(|&a, &b| match (x_of(a), x_of(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    });
}

#[derive(Default, bevy_ecs::resource::Resource)]
struct XOrderScratch(Vec<XOrderEntry>);

struct XOrderEntry {
    id: u32,
    x: f32,
    original_index: usize,
}

impl XOrderScratch {
    fn carry(&mut self, ids: &mut [u32], x_of: impl Fn(u32) -> Option<f32>) {
        if ids.len() < 2 {
            return;
        }
        self.0.clear();
        self.0.reserve(ids.len());
        for (original_index, &id) in ids.iter().enumerate() {
            let Some(x) = x_of(id) else {
                // Keep the existing comparator's behavior when an id has no position.
                carry_by_x(ids, x_of);
                return;
            };
            self.0.push(XOrderEntry { id, x, original_index });
        }
        if self.0.is_sorted_by(|a, b| a.x.total_cmp(&b.x).is_le()) {
            return;
        }
        // The old index breaks ties exactly as a stable sort would.
        self.0.sort_unstable_by(|a, b| {
            a.x.total_cmp(&b.x)
                .then_with(|| a.original_index.cmp(&b.original_index))
        });
        for (id, entry) in ids.iter_mut().zip(&self.0) {
            *id = entry.id;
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
        let mut scratch = std::mem::take(self.ecs_mut().get_resource_or_init::<XOrderScratch>().into_inner());
        // The lists are taken out for the pass, so the objects' places are read where they stand.
        let mut areas = std::mem::take(&mut self.area_objects_mut().0);
        let x_of = x_lookup(self.ecs());
        for a in areas.values_mut() {
            scratch.carry(&mut a.by_x, x_of);
        }
        self.area_objects_mut().0 = areas;
        *self.ecs_mut().resource_mut::<XOrderScratch>() = scratch;
    }
}

#[cfg(test)]
mod tests {
    use super::XOrderScratch;

    #[test]
    fn the_frame_carry_keeps_equal_x_entries_in_their_previous_order() {
        let positions = [f32::NAN, 1.0, 0.0, -0.0, 1.0, f32::NAN, -1.0];
        let mut ids = [0, 4, 2, 3, 1, 5, 6];
        let mut scratch = XOrderScratch::default();
        let x_of = |id| Some(positions[id as usize]);
        scratch.carry(&mut ids, x_of);
        assert_eq!(ids, [6, 3, 2, 4, 1, 0, 5]);
        scratch.carry(&mut ids, x_of);
        assert_eq!(ids, [6, 3, 2, 4, 1, 0, 5]);
    }

    /// `carry_by_x` uses a strict total preorder even when missing (`None`) positions are mixed among present ones,
    /// avoiding driftsort panics and placing missing entries after valid ones in their original relative order.
    #[test]
    fn carry_by_x_orders_missing_positions_transitively_without_panicking() {
        let mut ids: Vec<u32> = (0..32).collect();
        let x_of = |id: u32| (!id.is_multiple_of(3)).then_some((31 - id) as f32);
        let mut scratch = XOrderScratch::default();
        scratch.carry(&mut ids, x_of);
        let (present, missing): (Vec<u32>, Vec<u32>) = ids.iter().copied().partition(|&id| x_of(id).is_some());
        assert!(present.windows(2).all(|w| x_of(w[0]).unwrap() <= x_of(w[1]).unwrap()));
        assert_eq!(missing, (0..32).filter(|id| id % 3 == 0).collect::<Vec<_>>());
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
