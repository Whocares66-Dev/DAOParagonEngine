//! Direct terrain, raycast, and line-of-sight physics queries for Paragon mods.

use std::fmt;
use std::sync::Arc;

use bevy_ecs::resource::Resource;
use paragon_math::math::Vec3;

/// Result of a world physics raycast against static geometry or placeables.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceHit {
    pub point: Vec3,
    pub normal: Vec3,
    pub distance: f32,
}

/// Host-supplied physics scene queries wrapping Paragon's live PhysX/collision `Ground`.
pub trait PhysicsProvider: Send + Sync {
    /// Ground surface height under `(x, y, z)` using Dragon Age's standard `GroundHeight` probe.
    fn ground_height(&self, at: Vec3) -> Option<f32>;
    /// Ground surface point + normal directly under `at` (for terrain-hugging decals/effects).
    fn trace_ground_surface(&self, at: Vec3) -> Option<SurfaceHit>;
    /// Eye-to-eye line-of-sight check between two world points (`SIGHT_MASK = 0x24`).
    fn line_of_sight(&self, from: Vec3, to: Vec3) -> bool;
    /// Closest hit along segment `from -> to` against static geometry & placeables.
    fn raycast(&self, from: Vec3, to: Vec3) -> Option<SurfaceHit>;
}

/// Live physics/terrain/LOS query resource installed by the host whenever an area is loaded.
#[derive(Resource, Default, Clone)]
pub struct ModPhysics {
    provider: Option<Arc<dyn PhysicsProvider>>,
}

impl fmt::Debug for ModPhysics {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ModPhysics")
            .field("available", &self.provider.is_some())
            .finish()
    }
}

impl ModPhysics {
    pub fn new(provider: Arc<dyn PhysicsProvider>) -> Self {
        Self {
            provider: Some(provider),
        }
    }

    pub fn clear(&mut self) {
        self.provider = None;
    }

    pub fn is_available(&self) -> bool {
        self.provider.is_some()
    }

    pub fn ground_height(&self, at: Vec3) -> Option<f32> {
        self.provider.as_ref()?.ground_height(at)
    }

    pub fn trace_ground_surface(&self, at: Vec3) -> Option<SurfaceHit> {
        self.provider.as_ref()?.trace_ground_surface(at)
    }

    pub fn line_of_sight(&self, from: Vec3, to: Vec3) -> bool {
        self.provider.as_ref().is_none_or(|p| p.line_of_sight(from, to))
    }

    pub fn raycast(&self, from: Vec3, to: Vec3) -> Option<SurfaceHit> {
        self.provider.as_ref()?.raycast(from, to)
    }
}
