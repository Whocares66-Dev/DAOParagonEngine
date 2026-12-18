//! Keep the spatial walk in X order as objects move.

use crate::world::World;
use crate::world::resources::AreaObjects;
use crate::world::state::object::{ObjectType, place::Place};
use crate::world::state::object_table::Objects;
use bevy_ecs::entity_disabling::Disabled;
use bevy_ecs::prelude::{Changed, FromWorld, Mut, Query, Res, ResMut, Resource};
use bevy_ecs::query::Allow;
use bevy_ecs::system::{SystemParam, SystemState};

#[derive(SystemParam)]
struct XOrder<'w, 's> {
    places: Query<'w, 's, &'static Place, Allow<Disabled>>,
    objects: Res<'w, Objects>,
    lists: ResMut<'w, AreaObjects>,
}

#[derive(Resource, FromWorld)]
struct XOrderPass {
    order: SystemState<XOrder<'static, 'static>>,
    // Independent of joins, so they cannot consume a frame's changes.
    moved: SystemState<Query<'static, 'static, &'static Place, (Changed<Place>, Allow<Disabled>)>>,
    dirty: Vec<u32>,
}

impl XOrder<'_, '_> {
    fn split(&mut self) -> (&mut AreaObjects, impl Fn(u32) -> Option<f32> + '_) {
        let Self { places, objects, lists } = self;
        (lists, move |id| Some(places.get(objects.entity(id)?).ok()?.position.x))
    }
}

/// The x list carried to the objects' current places, as `CCArea::ResortObjectByX` (0x0067F660) carries one moved
/// object: each entry, in list order, moved toward the front past every neighbour whose x is strictly beyond its own,
/// stopping at the first that is not (an equal x, the two zeros, a NaN on either side) or that no object answers. An
/// id no object answers keeps its place. An entry moved toward the back is carried by the entries it should follow
/// moving past it, which for one object's move is the exe's own carry; with several moved in a frame the exe's order
/// is that of their moves, which a frame's pass cannot know.
pub(super) fn carry_by_x(ids: &mut [u32], x_of: impl Fn(u32) -> Option<f32>) {
    if ids.len() < 2 {
        return;
    }
    let mut last = x_of(ids[0]);
    for i in 1..ids.len() {
        let current = x_of(ids[i]);
        if let Some((left, x)) = last.zip(current)
            && left > x
        {
            // Sliding this entry left leaves the same object at the end of the sorted prefix.
            let mut at = i - 1;
            while at > 0 && x_of(ids[at - 1]).is_some_and(|before| before > x) {
                at -= 1;
            }
            ids[at..=i].rotate_right(1);
        } else {
            last = current;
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
        let ecs = self.ecs();
        let objects = ecs.resource::<Objects>();
        carry_by_x(&mut ids, |id| {
            ecs.get::<Place>(objects.entity(id)?).map(|p| p.position.x)
        });
        ids
    }

    /// Resolve the whole prefix through one Place query even during a long run of area joins.
    pub(super) fn join_by_x(&mut self, area: u32, object: u32, kind: ObjectType, x: f32) {
        let ecs = self.ecs_mut();
        ecs.init_resource::<XOrderPass>();
        ecs.resource_scope(|ecs, mut pass: Mut<XOrderPass>| {
            let mut order = pass.order.get_mut(ecs).expect("area objects");
            let (lists, x_of) = order.split();
            lists.0.entry(area).or_default().join(object, kind, x, x_of);
        });
    }

    /// Carry only lists with changed positions. Keep the order even off screen, so an object
    /// later moved onto another's x stays on the side it approached from (0x0067F660).
    pub fn carry_areas_by_x(&mut self) {
        let ecs = self.ecs_mut();
        ecs.init_resource::<XOrderPass>();
        ecs.resource_scope(|ecs, mut pass: Mut<XOrderPass>| {
            let XOrderPass { moved, order, dirty } = &mut *pass;
            let moved = moved.get(ecs).expect("object places");
            dirty.clear();
            for place in &moved {
                if !dirty.contains(&place.area) {
                    dirty.push(place.area);
                }
            }
            if dirty.is_empty() {
                return;
            }
            let mut order = order.get_mut(ecs).expect("area objects");
            let (lists, x_of) = order.split();
            for id in dirty.iter() {
                if let Some(area) = lists.0.get_mut(id) {
                    carry_by_x(&mut area.by_x, &x_of);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::carry_by_x;

    #[test]
    fn an_offscreen_crossing_keeps_its_order_when_the_objects_later_share_an_x() {
        use crate::math::Vec3;
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        let mut world = World::default();
        let active = world.add(ObjectType::Area, "active", "", world.module(), Vec3::ZERO);
        let actor = world.add(ObjectType::Creature, "actor", "", active, Vec3::ZERO);
        world.party_state_mut().selection.put(&[actor]);
        let retained = world.add(ObjectType::Area, "retained", "", world.module(), Vec3::ZERO);
        let left = world.add(ObjectType::Waypoint, "left", "", retained, Vec3::ZERO);
        let right = world.add(ObjectType::Waypoint, "right", "", retained, Vec3::X);
        world.carry_areas_by_x();
        world.ecs_mut().clear_trackers();

        // Read the stored order, since objects_by_x also sorts a copy at query time.
        let left_entity = world.entity_of(left).unwrap();
        world
            .ecs_mut()
            .entity_mut(left_entity)
            .insert(bevy_ecs::entity_disabling::Disabled);
        world.place_mut(left).unwrap().position.x = 2.0;
        // A join elsewhere must not consume the offscreen change.
        world.add(ObjectType::Waypoint, "other", "", active, Vec3::X);
        world.ecs_mut().clear_trackers();
        world.carry_areas_by_x();
        assert_eq!(world.area_lists(retained).unwrap().by_x, [right, left]);
        world.place_mut(left).unwrap().position.x = 1.0;
        world.carry_areas_by_x();
        assert_eq!(world.objects_by_x(retained), [right, left]);
    }

    #[test]
    fn replacing_the_world_carries_the_incoming_positions() {
        use crate::math::Vec3;
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        let mut host = World::default();
        host.carry_areas_by_x();
        let mut incoming = World::default();
        let area = incoming.add(ObjectType::Area, "area", "", incoming.module(), Vec3::ZERO);
        let a = incoming.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
        let b = incoming.add(ObjectType::Creature, "b", "", area, Vec3::X);
        incoming.carry_areas_by_x();
        incoming.place_mut(a).unwrap().position.x = 2.0;
        let world = incoming.move_into(host.ecs_mut());
        world.carry_areas_by_x();
        assert_eq!(world.area_lists(area).unwrap().by_x, [b, a]);
    }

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
