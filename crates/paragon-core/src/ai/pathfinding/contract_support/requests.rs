//! Path requests and their movement-update context.

use super::{Data, Mover, PathSearch, Randoms, Request, SafeProbe, Scene, Vec2, Vec3, WalkGrid, World};

/// One RequestPath call of a walk no creature makes, the far-goal byte clear.
pub(crate) fn request_once(
    g: &WalkGrid,
    search: &mut Option<PathSearch>,
    from: Vec2,
    to: Vec2,
    scene: Option<&dyn Scene>,
) -> Request {
    PathAsk {
        scene,
        ..PathAsk::plain(from, to)
    }
    .on(g, search, &mut Randoms::default())
}

/// One RequestPath call's inputs past the grid, the search and the random stream, by name; [`PathAsk::plain`] gives a
/// walk no creature makes (a mover of no table row, follower 0, the far-goal byte clear, no scene, no probe).
pub(crate) struct PathAsk<'a> {
    pub(crate) from: Vec2,
    pub(crate) to: Vec2,
    pub(crate) mover: Mover,
    pub(crate) follower: Option<usize>,
    pub(crate) far: &'a dyn Fn(Vec2) -> bool,
    pub(crate) scene: Option<&'a dyn Scene>,
    pub(crate) probe: Option<&'a SafeProbe>,
}

impl<'a> PathAsk<'a> {
    pub(crate) fn plain(from: Vec2, to: Vec2) -> Self {
        Self {
            from,
            to,
            mover: Mover::default(),
            follower: Some(0),
            far: &never_far,
            scene: None,
            probe: None,
        }
    }

    /// The call, over `g` with `search` and `rng`.
    pub(crate) fn on(self, g: &WalkGrid, search: &mut Option<PathSearch>, rng: &mut Randoms) -> Request {
        // The ends on the grid's floor, as a walk no creature makes asks them.
        g.request(
            search,
            self.from.extend(g.cell_height(self.from)),
            self.to.extend(g.cell_height(self.to)),
            self.mover,
            self.follower,
            self.far,
            self.scene,
            self.probe,
            rng,
        )
    }
}

/// One RequestPath call over `grid` for `object` as the host makes it: its stamp lifted in place about the search and
/// put back, a mover of no table row, the walker at its path's waypoint `next`, the far-goal byte clear.
pub(crate) fn grid_call(
    grid: &mut WalkGrid,
    search: &mut Option<PathSearch>,
    object: u32,
    next: usize,
    from: Vec2,
    to: Vec2,
) -> crate::ai::pathfinding::request_path::Answer {
    let own = grid.creature_stamp(object).copied();
    grid.lift_creature(object);
    let ask = PathAsk {
        follower: Some(next),
        ..PathAsk::plain(from, to)
    };
    let answer = ask.on(grid, search, &mut Randoms::default()).answer;
    if let Some(stamp) = own {
        grid.place_creature(object, stamp);
    }
    answer
}

/// No safe spot anywhere.
pub(crate) fn nowhere(_: &WalkGrid, _: Vec3, _: f32, _: Option<Vec2>, _: &SafeProbe) -> Option<Vec3> {
    None
}

/// A move update's context: no physics scene, no camera focus, `safe_spot` the safe-spot search.
pub(crate) fn walk_context(safe_spot: crate::ai::move_update::SafeSpot<'_>) -> crate::ai::move_update::PathContext<'_> {
    crate::ai::move_update::PathContext {
        scene: None,
        focus: None,
        safe_spot,
    }
}

/// One RequestPath call (`crate::ai::move_update::request_path`) with `grid` as the walk grid of the mover's area.
pub(crate) fn request_on(
    w: &mut World,
    tables: &dyn Data,
    ctx: &crate::ai::move_update::PathContext<'_>,
    grid: &mut WalkGrid,
    search: &mut Option<PathSearch>,
    call: crate::ai::move_update::PathCall,
) -> crate::ai::pathfinding::request_path::Answer {
    crate::test_support::on_walk_grid(w, call.object, grid, |w| {
        crate::ai::move_update::request_path(w, tables, ctx, search, call)
    })
}

pub(crate) fn never_far(_: Vec2) -> bool {
    false
}
