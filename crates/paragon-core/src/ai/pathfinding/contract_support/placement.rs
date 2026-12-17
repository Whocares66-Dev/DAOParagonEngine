//! Placement searches, physics scenes, and creature probes.

use super::{Data, Disc, Mover, Randoms, SafeProbe, Scene, Vec2, Vec3, WalkGrid, World};

/// FanSearch (0x0073DF70) on open ground: every ray passes, so only the grid and the jitter choose. The engine always
/// casts its rays ([`WalkGrid::fan_search_with`]); this is the tests' fixture for the search alone.
pub(crate) fn fan_search(
    g: &WalkGrid,
    start: Vec2,
    dir: Vec2,
    reach: f32,
    m: Mover,
    rng: &mut Randoms,
) -> Option<Vec2> {
    g.fan_search_with(start, dir, reach, m, rng, &|_| true, &|_| true)
}

/// The ground's z under the [`SnapHost`].
pub(crate) const SNAP_GROUND: f32 = 3.0;

/// A host for the snap a placement ends in (`SnapToGround` 0x006B1790): the ground at [`SNAP_GROUND`], the level's
/// shapes overlapping the capsule or not, a search answering `answer`; each search's point, reach and direction kept.
pub(crate) struct SnapHost {
    pub(crate) overlap: bool,
    pub(crate) answer: Option<Vec3>,
    asked: std::sync::Mutex<Vec<(Vec3, f32, Option<Vec2>)>>,
}

impl SnapHost {
    pub(crate) fn new(overlap: bool, answer: Option<Vec3>) -> Self {
        Self {
            overlap,
            answer,
            asked: std::sync::Mutex::new(Vec::new()),
        }
    }

    /// The searches asked, in order: the point, the reach, the direction.
    pub(crate) fn asked(&self) -> Vec<(Vec3, f32, Option<Vec2>)> {
        self.asked.lock().unwrap().clone()
    }
}

impl Data for SnapHost {
    fn ground_height(&self, _: Vec3) -> Option<f32> {
        Some(SNAP_GROUND)
    }
    fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
        Some(self.overlap)
    }
    fn controllers_overlap(
        &self,
        _: crate::world::placement::Placed,
        _: crate::world::placement::Placed,
    ) -> Option<bool> {
        Some(false)
    }
    fn get_safe_location(
        &self,
        _: Option<&WalkGrid>,
        at: Vec3,
        ask: crate::ai::pathfinding::placement::SafeLocationAsk,
        _: &SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        self.asked.lock().unwrap().push((at, ask.max_radius, None));
        Some(crate::test_support::found_or_nothing(self.answer))
    }
    fn nearest_free(
        &self,
        _: Option<&WalkGrid>,
        at: Vec3,
        dir: Vec2,
        reach: f32,
        _: &SafeProbe,
    ) -> Option<crate::world::placement::SafeSearch> {
        self.asked.lock().unwrap().push((at, reach, Some(dir)));
        Some(crate::test_support::found_or_nothing(self.answer))
    }
}

/// A host whose ground is at `z` everywhere and where nothing overlaps.
pub(crate) const fn flat_ground(z: f32) -> crate::test_support::Collision {
    crate::test_support::Collision {
        ground: Some(z),
        capsule_overlaps: Some(false),
        controllers_overlap: Some(false),
        line_of_sight: None,
        attack_line_of_sight: None,
        location_safe: None,
        walk_straight: None,
        safe: None,
    }
}

/// A physics scene of the tests: flat ground at `ground`, a sphere that touches a shape or not, every line clear but
/// the walk line where `walks` is false; the footprint's ray meets the probe's creatures alone.
pub(crate) struct Ground {
    pub(crate) ground: f32,
    pub(crate) sphere_clear: bool,
    pub(crate) walks: bool,
}

impl Ground {
    pub(crate) fn flat(ground: f32) -> Self {
        Self {
            ground,
            sphere_clear: true,
            walks: true,
        }
    }
}

impl Scene for Ground {
    fn ground_height(&self, _: Vec3) -> f32 {
        self.ground
    }
    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }
    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        self.walks
    }
    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool {
        probe.ray_clear(at, |_, _| None)
    }
    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        self.sphere_clear
    }
}

/// A creature's disc of 0.3 m, its id `id`, at (x, y).
pub(crate) fn disc(id: u32, x: f32, y: f32) -> Disc {
    Disc {
        id,
        centre: Vec2::new(x, y),
        radius: 0.3,
    }
}

/// `IsSegmentClearOfCreatures` (0x0073D780) for a mover of 0.3 m from `from` to `to` against `discs`: whether none
/// blocks.
pub(crate) fn segment_clear(from: Vec2, to: Vec2, discs: &[Disc]) -> bool {
    crate::world::placement::segment_clear_of_creatures(from, to, 0.3, discs)
}

/// Which of `among`, in that order, `mover`'s probe with the creature check lists as discs.
pub(crate) fn probe_discs(w: &World, mover: u32, among: &[u32]) -> Vec<u32> {
    let listed: Vec<u32> = crate::world::placement::safe_probe(w, &crate::game::NoTables, mover, true)
        .discs
        .iter()
        .map(|d| d.id)
        .collect();
    among.iter().copied().filter(|c| listed.contains(c)).collect()
}
