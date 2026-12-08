//! What the camera's rule tests share: a frame's inputs held by value ([`Stage`]) and a scene that answers as told and
//! keeps what it was asked ([`Scene`]).

use crate::*;
use paragon_math::math::angle::degrees_to_radians;
use paragon_math::math::{Vec2, Vec3};
use std::cell::RefCell;

/// Fixture: the client's size, pixels; the creature's height and personal space; the options' sensitivities (the
/// game's defaults, `MouseSensitivity` 1 and `MouseZoomSensitivity` 2).
pub const CLIENT: [f32; 2] = [1280.0, 720.0];
pub const TALL: f32 = 1.7;
pub const SPACE: f32 = 0.35;
pub const SENSITIVITY: f32 = 1.0;
pub const ZOOM_SENSITIVITY: f32 = 2.0;
/// Fixture: metres of ground a pixel of [`ground`].
pub const GROUND_SCALE: f32 = 0.01;

/// One question the camera asked the scene, with its arguments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Asked {
    Sweep {
        from: Vec3,
        to: Vec3,
        radius: f32,
        mask: u32,
    },
    Ray {
        from: Vec3,
        to: Vec3,
        mask: u32,
    },
    Sphere {
        at: Vec3,
        radius: f32,
        mask: u32,
    },
}

/// A scene that answers as told: every sweep touches at `sweep`, every ray is blocked or clear, and a sphere of at
/// least `sphere_blocked_from` metres meets the level (0 for every sphere, none for no sphere).
#[derive(Default)]
pub struct Scene {
    pub sweep: Option<Vec3>,
    pub ray_blocked: bool,
    pub sphere_blocked_from: Option<f32>,
    pub asked: RefCell<Vec<Asked>>,
}

impl Sweeps for Scene {
    fn camera_sweep(&self, from: Vec3, to: Vec3, radius: f32, mask: u32) -> Option<Vec3> {
        self.asked.borrow_mut().push(Asked::Sweep { from, to, radius, mask });
        self.sweep
    }

    fn ray_clear(&self, from: Vec3, to: Vec3, mask: u32) -> bool {
        self.asked.borrow_mut().push(Asked::Ray { from, to, mask });
        !self.ray_blocked
    }

    fn sphere_clear(&self, at: Vec3, radius: f32, mask: u32) -> bool {
        self.asked.borrow_mut().push(Asked::Sphere { at, radius, mask });
        self.sphere_blocked_from.is_none_or(|least| radius < least)
    }
}

pub fn close(a: f32, b: f32, tolerance: f32) -> bool {
    (a - b).abs() <= tolerance
}

/// The point a metre ahead that a rig as made (at the origin, looking along +y, 60 degrees) puts at the pixel
/// (`px`, `py`) of `client`: [`on_screen`]'s projection the other way.
pub fn pixel_point(client: [f32; 2], px: f32, py: f32) -> Vec3 {
    let half = (degrees_to_radians(FOV_CLOSE) / 2.0).tan();
    let aspect = client[0] / client[1];
    Vec3::new(
        (px / client[0] * 2.0 - 1.0) * half * aspect,
        1.0,
        (1.0 - py / client[1] * 2.0) * half,
    )
}

/// The ground under a pixel: x to the right and y up the screen, [`GROUND_SCALE`] metres a pixel, at any height.
#[expect(
    clippy::unnecessary_wraps,
    reason = "handed as the bench's ground_under, whose type answers an Option for a pixel off the ground"
)]
pub fn ground(pixel: [i32; 2], _height: f32) -> Option<Vec2> {
    Some(Vec2::new(
        pixel[0] as f32 * GROUND_SCALE,
        -(pixel[1] as f32) * GROUND_SCALE,
    ))
}

/// The options at the game's defaults.
pub fn options() -> Options {
    Options {
        sensitivity: SENSITIVITY,
        zoom_sensitivity: ZOOM_SENSITIVITY,
        invert_x: false,
        invert_y: false,
        edge_panning: false,
    }
}

/// A creature at `place`, facing +y.
pub fn target_at(place: Vec3) -> Target {
    Target {
        place,
        forward: Vec3::new(0.0, 1.0, 0.0),
        height: TALL,
        space: SPACE,
    }
}

/// A party member at `place`.
pub fn member_at(place: Vec3, selected: bool) -> Member {
    Member {
        place,
        selected,
        space: SPACE,
    }
}

/// What a frame is given, held by value: no input, the default options, a creature at the origin, no party, no
/// scene (every test of the level passes), the area camera's near plane and [`CLIENT`].
pub struct Stage {
    pub input: Input,
    pub options: Options,
    pub target: Option<Target>,
    pub party: Party,
    pub scene: Option<Scene>,
    pub near: f32,
    pub client: [f32; 2],
}

impl Default for Stage {
    fn default() -> Self {
        Self {
            input: Input::default(),
            options: options(),
            target: Some(target_at(Vec3::ZERO)),
            party: Party::default(),
            scene: None,
            near: AREA_NEAR,
            client: CLIENT,
        }
    }
}

impl Stage {
    /// With a scene that answers nothing blocked until told.
    pub fn with_scene() -> Self {
        Self {
            scene: Some(Scene::default()),
            ..Self::default()
        }
    }

    pub fn around(&self) -> Around<'_> {
        Around {
            scene: self.scene.as_ref().map(|scene| scene as &dyn Sweeps),
            ..Around::nothing()
        }
    }

    pub fn frame(&self) -> Frame<'_> {
        Frame {
            input: self.input,
            options: self.options,
            target: self.target,
            party: &self.party,
            near: self.near,
            client: self.client,
            around: self.around(),
            ground_under: &ground,
        }
    }

    /// What the scene was asked so far, in order.
    pub fn asked(&self) -> Vec<Asked> {
        self.scene
            .as_ref()
            .map_or_else(Vec::new, |scene| scene.asked.borrow().clone())
    }

    /// The scene, which the stage has ([`Stage::with_scene`]).
    pub fn scene_mut(&mut self) -> &mut Scene {
        self.scene.as_mut().expect("a stage with a scene")
    }
}
