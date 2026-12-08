//! `CCArea`'s placement searches: `IsLocationSafe`, `FanSearch`, `GetSafeLocation`, `NearestFree`, `WalkLine`.

use crate::ai::movement::path_search::Mover;
use crate::ai::pathfinding::grid::WalkGrid;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::random::Randoms;
use crate::world::placement::SafeProbe;
use crate::world::placement::SafeSearch;
use std::ops::Deref;

pub use paragon_pathfinding::placement::{
    ARRIVAL_REACH, SAFE_SPHERE_MASK, SAFE_SPHERE_RADIUS, SafeLocationAsk, WALK_SEGMENT_LIFT, walk_segment,
};
#[cfg(test)]
pub(crate) use paragon_pathfinding::placement::{JITTER_OFFSET, JITTER_SPAN};

/// The physics scene's answers the walk grid's searches ask of the host: the level's shapes and the placeables', and
/// the creatures' controllers for the one ray that sees them. With no scene (a grid alone), nothing is cast: every line
/// is clear and a point's height is the grid's.
pub trait Scene {
    /// `GroundHeight` (0x00685430): the ground's height under a point, asked at the point's z; that z where nothing is
    /// met.
    fn ground_height(&self, at: Vec3) -> f32;

    /// `CCArea::IsSegmentClearExceptMover` (0x0067CFA0) with its creatures-excluded flag: whether the segment between
    /// two points meets none of the level's or the placeables' shapes (GetSafeLocation's reachable ray at 0x0073E575,
    /// the fan search's at 0x0073E1DC and 0x0073E2C9).
    fn segment_clear_except_creatures(&self, from: Vec3, to: Vec3) -> bool;

    /// `CCArea::WalkLine` (0x00685920): whether a mover of width `radius` walks the straight line between two points
    /// through the level's shapes, its three segments raised by `lift` (WalkLine's fourth argument, which it hands each
    /// `WalkSegment` 0x00685790 as the segment's lift: [`walk_segment`]) and climbing `clearance` at most (the area
    /// grid's, `GetGridClearance` 0x0067C950: [`World::grid_clearance`](crate::world::World::grid_clearance)).
    /// RequestPath's last fallback lifts by [`WALK_SEGMENT_LIFT`] (0x0073EE88), `UpdateController`'s move of a creature
    /// with no controller by its height ([`crate::ai::movement::no_capsule_move`]).
    fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool;

    /// `CCArea::IsLocationSafe`'s ray at a candidate (0x0073DEA1 to 0x0073DF06 over 0x0067CFA0): across the probe's
    /// footprint at `at`, clear where its closest hit is nothing or the mover's own controller, and no creature of the
    /// probe's stands there.
    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool;

    /// `World::OverlapSphereNearest` (0x006493E0) as GetSafeLocation asks it (0x0073E433 to 0x0073E481): whether a
    /// sphere of `radius` about `centre` touches no shape of the scene under `mask`. A scene with no physics world
    /// touches nothing.
    fn sphere_clear(&self, centre: Vec3, radius: f32, mask: u32) -> bool;
}

/// The scene of a search over the walk grid alone, with no host's physics: a point's height is the one it is asked at,
/// no line, segment or sphere meets anything, and IsLocationSafe's ray meets only the probe's creatures
/// ([`SafeProbe::creatures_clear`]), as the engine's casts answer with no physics scene.
pub struct GridAlone;

impl Scene for GridAlone {
    fn ground_height(&self, at: Vec3) -> f32 {
        at.z
    }

    fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
        true
    }

    fn walk_line(&self, _: Vec3, _: Vec3, _: f32, _: f32, _: f32) -> bool {
        true
    }

    fn location_ray_clear(&self, probe: &SafeProbe, at: Vec3) -> bool {
        probe.creatures_clear(at.xy())
    }

    fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
        true
    }
}

impl WalkGrid {
    pub fn is_location_safe_in(&self, scene: Option<&dyn Scene>, at: Vec3, probe: &SafeProbe) -> bool {
        let scene = super::placement::EngineScene {
            scene,
            probe: Some(probe),
        };
        let engine_probe = paragon_pathfinding::placement::SafeProbe {
            half: probe.half,
            ..Default::default()
        };
        self.deref().is_location_safe_in(Some(&scene), at, &engine_probe)
    }

    pub fn nearest_free(
        &self,
        scene: Option<&dyn Scene>,
        at: Vec3,
        dir: Vec2,
        reach: f32,
        probe: &SafeProbe,
    ) -> Option<Vec3> {
        let scene = super::placement::EngineScene {
            scene,
            probe: Some(probe),
        };
        let engine_probe = paragon_pathfinding::placement::SafeProbe {
            half: probe.half,
            ..Default::default()
        };
        self.deref().nearest_free(Some(&scene), at, dir, reach, &engine_probe)
    }
    pub fn fan_search_with(
        &self,
        start: Vec2,
        dir: Vec2,
        reach: f32,
        m: Mover,
        rng: &mut Randoms,
        safe: &dyn Fn(Vec2) -> bool,
        line: &dyn Fn(Vec2) -> bool,
    ) -> Option<Vec2> {
        self.deref()
            .fan_search_with(start, dir, reach, m.into(), rng, safe, line)
    }
    #[cfg(test)]
    pub(crate) fn ring(at: Vec2, r: f32, step: f32) -> Vec<Vec2> {
        paragon_pathfinding::grid::WalkGrid::ring(at, r, step)
    }
    pub fn get_safe_location(
        &self,
        scene: Option<&dyn Scene>,
        at: Vec3,
        ask: SafeLocationAsk,
        probe: &SafeProbe,
    ) -> SafeSearch {
        let scene = super::placement::EngineScene {
            scene,
            probe: Some(probe),
        };
        let engine_probe = paragon_pathfinding::placement::SafeProbe {
            half: probe.half,
            ..Default::default()
        };
        self.deref()
            .get_safe_location(Some(&scene), at, ask, &engine_probe)
            .into()
    }
}

/// Supplies the World's scene and probe to the independent grid queries.
pub(super) struct EngineScene<'a> {
    pub scene: Option<&'a dyn Scene>,
    pub probe: Option<&'a SafeProbe>,
}

impl EngineScene<'_> {
    pub(super) fn as_scene(&self) -> Option<&dyn paragon_pathfinding::placement::Scene> {
        (self.scene.is_some() || self.probe.is_some()).then_some(self)
    }
}

impl paragon_pathfinding::placement::Scene for EngineScene<'_> {
    fn ground_height(&self, at: Vec3) -> f32 {
        self.scene.unwrap_or(&GridAlone).ground_height(at)
    }
    fn segment_clear_except_creatures(&self, from: Vec3, to: Vec3) -> bool {
        self.scene
            .unwrap_or(&GridAlone)
            .segment_clear_except_creatures(from, to)
    }
    fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool {
        self.scene
            .unwrap_or(&GridAlone)
            .walk_line(from, to, radius, lift, clearance)
    }
    fn location_ray_clear(&self, probe: &paragon_pathfinding::placement::SafeProbe, at: Vec3) -> bool {
        let scene = self.scene.unwrap_or(&GridAlone);
        if let Some(probe) = self.probe {
            return scene.location_ray_clear(probe, at);
        }
        let own = SafeProbe {
            half: probe.half,
            ..Default::default()
        };
        scene.location_ray_clear(&own, at)
    }
    fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool {
        self.scene.unwrap_or(&GridAlone).sphere_clear(at, radius, mask)
    }
}
impl From<paragon_pathfinding::placement::SafeSearch> for SafeSearch {
    fn from(answer: paragon_pathfinding::placement::SafeSearch) -> Self {
        match answer {
            paragon_pathfinding::placement::SafeSearch::Found(at) => Self::Found(at),
            paragon_pathfinding::placement::SafeSearch::Stopped(at) => Self::Stopped(at),
            paragon_pathfinding::placement::SafeSearch::Nothing => Self::Nothing,
        }
    }
}
