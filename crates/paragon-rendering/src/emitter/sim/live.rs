//! An emitter's live parameter block (`LoadLiveParametersFromBlueprint` 0x0053EEB0, `GetExportValue` 0x0053DAD0).

use super::super::blueprint::Emitter;
use super::super::tag;
use paragon_math::math::Vec3;

/// An emitter's live values (the node's block from +0x33C, copied from the blueprint by
/// `LoadLiveParametersFromBlueprint` 0x0053EEB0): what a clip writes through its export tag, and what the steps read.
/// Angles in radians.
#[derive(Clone, Debug)]
pub struct Live {
    pub birth_rate: f32,
    pub birth_rate_range: f32,
    pub life: f32,
    pub life_range: f32,
    pub scale_range: f32,
    pub speed: f32,
    pub speed_range: f32,
    pub acceleration: f32,
    pub gravity: f32,
    pub spin: f32,
    pub spin_range: f32,
    pub spin_acceleration: f32,
    pub spawn_spread: [f32; 2],
    pub movement_spread: [f32; 2],
    pub movement_delay: f32,
    pub colour: [f32; 4],
    pub scale_x: f32,
    pub scale_y: f32,
    pub world_acceleration: Vec3,
    /// The splat's colour multiplier (tag 37): its splat's, where it has one (0x0053DAD0).
    pub splat_colour: [f32; 4],
    pub attraction: f32,
    pub radius: f32,
}

impl Live {
    /// The blueprint's values as the maker copies them (0x00560A0E): a physics emitter (0x00560E10) copies no
    /// acceleration or rotational acceleration and has no movement spread (0x00560F33-0x00560F39). The spreads are
    /// degrees in the file, radians from the loader (0x00592C60).
    pub fn of(e: &Emitter) -> Self {
        let physics = e.is_physics_emitter;
        let unless_physics = |x: f32| if physics { 0.0 } else { x };
        let radians = paragon_math::math::angle::degrees_to_radians;
        Self {
            birth_rate: e.birth_rate,
            birth_rate_range: e.birth_rate_range,
            life: e.life,
            life_range: e.life_range,
            scale_range: e.scale_range,
            speed: e.initial_speed,
            speed_range: e.initial_speed_range,
            acceleration: unless_physics(e.acceleration),
            gravity: e.gravity_multiplier,
            spin: e.initial_rotation_speed,
            spin_range: e.initial_rotation_speed_range,
            spin_acceleration: unless_physics(e.rotational_acceleration),
            spawn_spread: [e.spawn_spread_x, e.spawn_spread_y].map(radians),
            movement_spread: [e.movement_spread_x, e.movement_spread_y].map(|s| unless_physics(radians(s))),
            movement_delay: e.inv_movement_spread_update_delay,
            colour: e.age_map_colour_multiplier,
            scale_x: e.age_map_scale_x_multiplier,
            scale_y: e.age_map_scale_y_multiplier,
            world_acceleration: Vec3::from_array(e.world_axis_acceleration),
            splat_colour: e.splat.as_ref().map_or([1.0; 4], |s| s.colour_multiplier),
            attraction: e.target_attraction,
            radius: e.target_radius,
        }
    }

    /// The value its export tag reads (`ObjectNodeEmitter::GetExportValue` 0x0053DAD0), as a clip's key holds it; a
    /// tag that is not an emitter's reads zeros.
    pub fn value(&self, parameter: u32) -> [f32; 4] {
        let one = |x: f32| [x, 0.0, 0.0, 0.0];
        match parameter {
            tag::LIFE => one(self.life),
            tag::LIFE_RANGE => one(self.life_range),
            tag::BIRTH_RATE => one(self.birth_rate),
            tag::BIRTH_RATE_RANGE => one(self.birth_rate_range),
            tag::INITIAL_SPEED => one(self.speed),
            tag::INITIAL_SPEED_RANGE => one(self.speed_range),
            tag::ACCELERATION => one(self.acceleration),
            tag::GRAVITY => one(self.gravity),
            tag::ROTATION_SPEED => one(self.spin),
            tag::ROTATION_SPEED_RANGE => one(self.spin_range),
            tag::SPAWN_SPREAD_X => one(self.spawn_spread[0]),
            tag::SPAWN_SPREAD_Y => one(self.spawn_spread[1]),
            tag::MOVEMENT_SPREAD_X => one(self.movement_spread[0]),
            tag::MOVEMENT_SPREAD_Y => one(self.movement_spread[1]),
            tag::MOVEMENT_DELAY => one(self.movement_delay),
            tag::SCALE_RANGE => one(self.scale_range),
            tag::COLOUR_MULTIPLIER => self.colour,
            tag::SPLAT_COLOUR_MULTIPLIER => self.splat_colour,
            tag::SCALE_X_MULTIPLIER => one(self.scale_x),
            tag::SCALE_Y_MULTIPLIER => one(self.scale_y),
            tag::ROTATIONAL_ACCELERATION => one(self.spin_acceleration),
            tag::WORLD_AXIS_ACCELERATION => {
                let Vec3 { x, y, z } = self.world_acceleration;
                [x, y, z, 0.0]
            }
            tag::TARGET_ATTRACTION => one(self.attraction),
            tag::TARGET_RADIUS => one(self.radius),
            _ => [0.0; 4],
        }
    }

    /// A clip's key written to the value its tag names, as it is keyed, with no conversion: a keyed spread is taken in
    /// radians, the unit the live value holds.
    pub fn set(&mut self, parameter: u32, v: [f32; 4]) {
        match parameter {
            tag::LIFE => self.life = v[0],
            tag::LIFE_RANGE => self.life_range = v[0],
            tag::BIRTH_RATE => self.birth_rate = v[0],
            tag::BIRTH_RATE_RANGE => self.birth_rate_range = v[0],
            tag::INITIAL_SPEED => self.speed = v[0],
            tag::INITIAL_SPEED_RANGE => self.speed_range = v[0],
            tag::ACCELERATION => self.acceleration = v[0],
            tag::GRAVITY => self.gravity = v[0],
            tag::ROTATION_SPEED => self.spin = v[0],
            tag::ROTATION_SPEED_RANGE => self.spin_range = v[0],
            tag::SPAWN_SPREAD_X => self.spawn_spread[0] = v[0],
            tag::SPAWN_SPREAD_Y => self.spawn_spread[1] = v[0],
            tag::MOVEMENT_SPREAD_X => self.movement_spread[0] = v[0],
            tag::MOVEMENT_SPREAD_Y => self.movement_spread[1] = v[0],
            tag::MOVEMENT_DELAY => self.movement_delay = v[0],
            tag::SCALE_RANGE => self.scale_range = v[0],
            tag::COLOUR_MULTIPLIER => self.colour = v,
            tag::SPLAT_COLOUR_MULTIPLIER => self.splat_colour = v,
            tag::SCALE_X_MULTIPLIER => self.scale_x = v[0],
            tag::SCALE_Y_MULTIPLIER => self.scale_y = v[0],
            tag::ROTATIONAL_ACCELERATION => self.spin_acceleration = v[0],
            tag::WORLD_AXIS_ACCELERATION => self.world_acceleration = Vec3::new(v[0], v[1], v[2]),
            tag::TARGET_ATTRACTION => self.attraction = v[0],
            tag::TARGET_RADIUS => self.radius = v[0],
            _ => {}
        }
    }
}
