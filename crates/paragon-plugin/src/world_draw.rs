//! Cursor world-pick mirror and declarative 3D ground overlay drawing in game coordinates.

use bevy_color::Color;
use bevy_ecs::resource::Resource;
use paragon_math::math::Vec3;

/// Read-only mirror of Paragon's 3D world cursor pick (`UnderCursor`) in game coordinates.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub enum ModCursorTarget {
    #[default]
    Nothing,
    Object(u32),
    Ground {
        at: Vec3,
        walkable: bool,
    },
}

impl ModCursorTarget {
    pub fn object(self) -> Option<u32> {
        match self {
            Self::Object(id) => Some(id),
            _ => None,
        }
    }

    pub fn ground(self) -> Option<(Vec3, bool)> {
        match self {
            Self::Ground { at, walkable } => Some((at, walkable)),
            _ => None,
        }
    }
}

/// Kind of ground-projected 3D decal sprite submitted via [`WorldOverlay::GroundDecal`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GroundDecalKind {
    /// Small glowing ring matching Dragon Age's widened `vfx_selparty` path dots.
    TrailRing,
    /// Dragon Age's compass-star movement destination indicator (`vfx_movetarget.dds`).
    MoveTarget,
}

/// One 3D world overlay primitive submitted by a mod in **game coordinates** (Z-up, meters).
/// The host automatically transforms coordinates through `LevelRoot` and draws them cleanly.
#[derive(Clone, Debug, PartialEq)]
pub enum WorldOverlay {
    /// A segmented polyline lifted slightly off the ground.
    Path { points: Vec<Vec3>, color: Color },
    /// A horizontal circle lying on the ground at `center`.
    Ring { center: Vec3, radius: f32, color: Color },
    /// A ground destination marker (ring + inner cross/diamond) at `center`.
    Marker { center: Vec3, radius: f32, color: Color },
    /// A flat textured 3D ground decal lying parallel to the ground at `center`.
    GroundDecal {
        center: Vec3,
        radius: f32,
        kind: GroundDecalKind,
        color: Color,
    },
}

/// Per-frame declarative 3D world overlay buffer. Mods submit overlays each frame (or clear them);
/// the host renders them in the 3D scene automatically.
#[derive(Resource, Default, Debug)]
pub struct ModWorldDraw {
    overlays: Vec<WorldOverlay>,
}

impl ModWorldDraw {
    pub fn clear(&mut self) {
        self.overlays.clear();
    }

    pub fn path(&mut self, points: Vec<Vec3>, color: Color) {
        if points.len() >= 2 {
            self.overlays.push(WorldOverlay::Path { points, color });
        }
    }

    pub fn ring(&mut self, center: Vec3, radius: f32, color: Color) {
        if radius > 0.0 {
            self.overlays.push(WorldOverlay::Ring { center, radius, color });
        }
    }

    pub fn marker(&mut self, center: Vec3, radius: f32, color: Color) {
        if radius > 0.0 {
            self.overlays.push(WorldOverlay::Marker { center, radius, color });
        }
    }

    pub fn ground_decal(&mut self, center: Vec3, radius: f32, kind: GroundDecalKind, color: Color) {
        if radius > 0.0 {
            self.overlays.push(WorldOverlay::GroundDecal {
                center,
                radius,
                kind,
                color,
            });
        }
    }

    pub fn overlays(&self) -> &[WorldOverlay] {
        &self.overlays
    }
}
