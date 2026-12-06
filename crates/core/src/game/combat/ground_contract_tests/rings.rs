//! The ground's requirements: the melee rings (the ground page's properties 1 to 5), a file a mechanism under `rings/`.
//! A test builds a target's rings as its model's build does, claims and finds places on them as the melee approach and
//! the swing do, refreshes them as the owner's update does, ends commands as the shared end does, and reads what the
//! approach is given (a point, or none: its -5), what a script is given (GetMeleeRingPosition, GetCreaturesInMeleeRing)
//! and the strike point a turn and a swing aim at.
//!
//! Every creature here stands in the hero's area and faces +Y, so a bearing (degrees clockwise from +Y) is also a
//! direction from its facing. A place p of a ring spans the bearings 9p to 9p + 9 from the ring's centre; the claim's
//! point stands on the place's middle ray, at 9p + 4.5. The fixtures' install is [`Book`].

use crate::game::combat::contract_support::*;

/// A creature of `row` at `at` with crust nodes `nodes`.
fn with_nodes(world: &mut World, row: i32, at: Vec3, nodes: &[(i32, Vec3)]) -> u32 {
    let c = creature(world, row, at);
    world.model_state_mut(c).unwrap().posed.crust_nodes = nodes.to_vec();
    c
}

/// `owner`'s refresh with the walk grid's ring and triangle tests given and the ground at 0.
fn walled(
    world: &mut World,
    owner: u32,
    ring_clear: &dyn Fn(Vec2, f32) -> bool,
    wedge_clear: &dyn Fn([Vec2; 3]) -> bool,
) {
    let cell_height = |_: Vec2| 0.0;
    refresh(
        world,
        owner,
        &RingWalls {
            ring_clear,
            wedge_clear,
            cell_height: &cell_height,
        },
    );
}

mod approach;
mod build;
mod claim;
mod reads;
mod refresh;
mod release;
