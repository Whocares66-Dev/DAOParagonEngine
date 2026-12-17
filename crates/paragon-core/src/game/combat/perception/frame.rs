//! Frame snapshots of the candidate creatures and party tracking.

use super::Survival;
use crate::game::combat;
use crate::world::World;
use crate::world::area::creature_tree::{RoomsSeen, rebuild_creature_trees};
use crate::world::properties::set::CreatureProperties;
use crate::world::state::activity::Activity;
use crate::world::state::object::{Object, ObjectType};
use crate::world::state::object_table::ObjectId;
use bevy_ecs::query::QueryState;
use std::sync::Arc;

/// What perception takes once a frame, before the creatures' updates (`World_Update` 0x0064B010): the candidates, every
/// creature active and alive as the frame begins (the leaves of the trees just rebuilt), the milliseconds since the
/// last frame perceived (the countdowns count in explore and combat only; a gap is one frame at most), and the party's
/// tracking.
#[derive(Clone, Debug)]
pub struct PerceptionFrame {
    pub(super) candidates: Arc<Vec<u32>>,
    pub(super) frame_ms: f32,
    pub(super) tracking: Survival,
}

#[derive(bevy_ecs::resource::Resource)]
struct CandidateCache {
    query: QueryState<
        (
            &'static ObjectId,
            &'static Object,
            &'static Activity,
            &'static CreatureProperties,
        ),
        bevy_ecs::query::With<crate::game::combat::CreatureData>,
    >,
    ids: Arc<Vec<u32>>,
}

impl bevy_ecs::world::FromWorld for CandidateCache {
    fn from_world(ecs: &mut bevy_ecs::world::World) -> Self {
        Self {
            query: ecs.query_filtered(),
            ids: Arc::default(),
        }
    }
}

/// The head of a frame's perception: the creature trees rebuilt before the creatures' updates and in every mode
/// (World_Update's, [`rebuild_creature_trees`]), then, where the mode perceives (explore and combat alone,
/// `GameMode::perceives`, 0x006B89B0), what each creature's [`super::perceive_one`] takes. `view` answers whether the second
/// creature stands in a room the first's room sees; `rooms` is as [`rebuild_creature_trees`]'.
pub fn begin_perception(
    world: &mut World,
    view: &dyn Fn(&World, u32, u32) -> bool,
    rooms: RoomsSeen<'_>,
) -> Option<PerceptionFrame> {
    let clock = world.clock_mut();
    let frame_ms = ((clock.now - clock.perceive_clock).clamp(0.0, 1.0) * 1000.0) as f32;
    clock.perceive_clock = clock.now;
    rebuild_creature_trees(world, view, rooms);
    perception_frame(world, frame_ms)
}

/// Direct updates use the existing area trees and the creature's own elapsed time, without
/// advancing the perception clock for all other creatures.
pub(crate) fn perception_frame(world: &mut World, frame_ms: f32) -> Option<PerceptionFrame> {
    if !world.game_mode_controller().mode().perceives() {
        return None;
    }
    let tracking = world.tracking().survival;
    let ecs = world.ecs_mut();
    ecs.get_resource_or_init::<CandidateCache>();
    let candidates = ecs.resource_scope(|ecs, cache: bevy_ecs::change_detection::Mut<CandidateCache>| {
        let CandidateCache { query, ids } = cache.into_inner();
        // Reuse the buffer once the previous frame is dropped. A retained frame keeps its own snapshot.
        if Arc::get_mut(ids).is_none() {
            *ids = Arc::default();
        }
        let candidates = Arc::make_mut(ids);
        candidates.clear();
        candidates.extend(
            query
                .iter(ecs)
                .filter(|(_, object, activity, properties)| {
                    object.kind == ObjectType::Creature
                        && activity.active
                        && properties.current(combat::HEALTH) as i32 > 0
                })
                .map(|(id, ..)| id.0),
        );
        candidates.sort_unstable();
        Arc::clone(ids)
    });
    Some(PerceptionFrame {
        candidates,
        frame_ms,
        tracking,
    })
}

/// What a perceiver's update is asked of the host: `view` whether the second creature stands in a room the first's room
/// sees (the room's visibility list and its own room; a creature in no room sees no one), `rooms` the rooms a
/// creature's room sees (its newcomers' query is made with them, its room +0x278, 0x006B8674), and `sight`, asked of a
/// hostile newcomer only, the rest: in another room the rooms connected through open doors (0x00687EC0), and always the
/// eye-to-eye segment (0x0067C530, z + 1.8, closed doors and collision placeables blocking, creatures not).
#[derive(Clone, Copy)]
pub struct Senses<'a> {
    pub view: &'a dyn Fn(&World, u32, u32) -> bool,
    pub rooms: RoomsSeen<'a>,
    pub sight: &'a dyn Fn(&World, u32, u32) -> bool,
}

#[cfg(test)]
mod frame_tests {
    use super::begin_perception;
    use crate::math::Vec3;
    use crate::test_support;
    use crate::world::World;
    use crate::world::rooms::RoomMask;

    #[test]
    fn a_retained_frame_keeps_its_candidates_when_the_next_frame_starts() {
        let (mut world, area) = test_support::world();
        let id = test_support::creature(&mut world, area, 1, Vec3::ZERO);
        test_support::set_health(&mut world, id, 10.0);
        world.activity_mut(id).unwrap().active = true;
        let view = |_: &World, _, _| true;
        let rooms = |_: &World, _| RoomMask::ALL;

        let first = begin_perception(&mut world, &view, &rooms).unwrap();
        assert_eq!(first.candidates.as_slice(), [id]);
        let next = test_support::creature(&mut world, area, 1, Vec3::ZERO);
        test_support::set_health(&mut world, next, 10.0);
        world.activity_mut(next).unwrap().active = true;
        world.activity_mut(id).unwrap().active = false;
        let second = begin_perception(&mut world, &view, &rooms).unwrap();
        assert_eq!(first.candidates.as_slice(), [id]);
        assert_eq!(second.candidates.as_slice(), [next]);
        drop(second);

        let third = begin_perception(&mut world, &view, &rooms).unwrap();
        assert_eq!(third.candidates.as_slice(), [next]);
    }
}
