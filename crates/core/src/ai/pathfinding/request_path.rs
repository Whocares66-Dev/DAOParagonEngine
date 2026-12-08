//! RequestPath's bridge to the World's placement scene.
use super::Mover;
use super::grid::WalkGrid;
use super::placement::Scene;
use crate::math::{Vec2, Vec3};
use crate::random::Randoms;
use crate::world::placement::SafeProbe;
pub use paragon_pathfinding::request_path::*;
use std::ops::Deref;
impl WalkGrid {
    pub fn ends_need_rays(&self, search: &Option<PathSearch>, from: Vec2, to: Vec2, m: Mover) -> bool {
        self.deref().ends_need_rays(search, from, to, m.into())
    }
    pub fn request(
        &self,
        search: &mut Option<PathSearch>,
        from: Vec2,
        to: Vec2,
        m: Mover,
        follower: Option<usize>,
        far: &dyn Fn(Vec2) -> bool,
        scene: Option<&dyn Scene>,
        probe: Option<&SafeProbe>,
        rng: &mut Randoms,
    ) -> Request {
        let scene = super::placement::EngineScene { scene, probe };
        let engine_probe = probe.map(|probe| paragon_pathfinding::placement::SafeProbe {
            half: probe.half,
            ..Default::default()
        });
        self.deref().request(
            search,
            from,
            to,
            m.into(),
            follower,
            far,
            scene.as_scene(),
            engine_probe.as_ref(),
            rng,
        )
    }
    pub fn find_path(&self, from: Vec2, to: Vec2, scene: Option<&dyn Scene>, rng: &mut Randoms) -> Option<Vec<Vec3>> {
        let scene = super::placement::EngineScene { scene, probe: None };
        self.deref().find_path(from, to, scene.as_scene(), rng)
    }
    pub fn find_route(&self, from: Vec2, to: Vec2, m: Mover) -> Option<Route> {
        self.deref().find_route(from, to, m.into())
    }
    pub fn find_route_with(
        &self,
        from: Vec2,
        to: Vec2,
        m: Mover,
        smooth: bool,
        scene: Option<&dyn Scene>,
        rng: &mut Randoms,
    ) -> Option<Route> {
        let scene = super::placement::EngineScene { scene, probe: None };
        self.deref()
            .find_route_with(from, to, m.into(), smooth, scene.as_scene(), rng)
    }
}
