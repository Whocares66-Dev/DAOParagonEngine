//! A creature's character controller (#72): the capsule the engine walks each creature by, how it moves, collides and
//! slides.
//!
//! **Ported from** NVIDIA PhysX's character controller, `physx/source/physxcharacterkinematic/src/CctCharacterController.cpp`
//! of https://github.com/NVIDIA-Omniverse/PhysX at commit b97365c6ddb32fda8469bc788ec18024862b0368 (PhysX 5), BSD 3-Clause,
//! Copyright (c) 2008-2025 NVIDIA Corporation (THIRD-PARTY-NOTICES.md has the licence). Taken, in Rust:
//! `SweepTest::moveCharacter` ([`SweepTest::move_character`]: the up, side and down passes, the step offset, constrained
//! climbing, the slope limit and the walk experiment), `SweepTest::doSweepTest` ([`SweepTest::do_sweep_test`]: collide
//! and slide), `collisionResponse` and `computeReflexionVector` ([`collision_response`]), `decomposeVector` and
//! `testSlope` (`CctUtils.h`), and `Controller::move`'s second run and its other controllers as obstacles (each a capsule
//! of its own size). Left out: the box controller, user obstacles, riding moving objects, overlap recovery, tessellation,
//! the hit callbacks, debug rendering and the touched-geometry cache; the sweeps themselves use CPU PhysX 5.9.1 (#306), and
//! `CollideGeoms`, the nearest of them kept with a contact at distance 0 dropped (no overlap recovery), is the shim's
//! `dl_collision_sweep_first` (#246).
//!
//! **Where Dragon Age's PhysX (2.8, the game's own) behaves otherwise than PhysX 5**, the game's behaviour is kept, as
//! DAOLib dev/PATHFINDING.md, "The controller's descriptor and its move" (24fd634), records it (each marked `VANILLA`
//! below; not yet compared side by side in Eluvian, #72):
//! 1. what is left of a way is slid along a surface only while it is under half a metre (PhysX 5 always slides);
//! 2. the up pass sweeps up to ten times (PhysX 5: once when the move goes sideways);
//! 3. constrained climbing tests only the height of what the fall met (PhysX 5 also asks that the side pass met a static
//!    triangle steeper than the slope limit, with a sensor sweep, and that the fall did not land on another controller);
//! 4. the steep-ground test takes any touch that is not another controller (PhysX 5: a static triangle rising more than
//!    the step offset above the capsule's bottom), its normal the touch's (PhysX 5: the triangle's);
//! 5. the second run's fall still takes back the step (PhysX 5 skips that in the walk experiment);
//! 6. the fall gets nine more sweeps whenever its first touch is another controller (PhysX 5: only where the hit callback
//!    asks to slide);
//! 7. no overlap recovery;
//! 8. a pass ends when what is left is under the least distance (PhysX 5: at it or under).
//!
//! **What DAOrigins.exe asks of it** [C]: the capsule is made by `CCCreature::CreatePhysicsController` 0x006B1ED0 through
//! `Physics::PhysicsScene::CreateController` 0x00821B40 (slope limit 0.5000017, skin 0.1 m, step 0.5 m, z up,
//! constrained climbing; other creatures met while their interaction is on, walk.rs `obstacles`), and moved each frame by
//! 0x006B6880 ([`step`]); 0x006B2220 reads its place back into the creature.

/// The step a capsule climbs (the step offset, 0x006B1ED0's descriptor).
pub const STEP_OFFSET: f32 = 0.5;
/// How far short of what it meets the capsule stops (the contact offset, the descriptor's skin width).
pub const SKIN: f32 = 0.1;
/// The slope limit as the cosine of the steepest ground stood on: cos 60 degrees plus a millionth, the float 0.5000017
/// (0x006B1ED0); ground whose normal's z is under it is too steep.
pub const SLOPE_LIMIT: f32 = 0.500_001_7;
/// `MAX_ITER`.
const MAX_ITER: u32 = 10;
/// The sweeps the fall gets more when its first touch is another controller.
const MORE_ON_A_CONTROLLER: u32 = 9;
/// The least distance 0x006B6880 asks for.
pub const MIN_DIST: f32 = 0.001;
/// The fall of each frame's move: a distance, not a speed (0x006B6880).
pub const FALL: f32 = -9.81;
/// The groups the move meets (0x006B6880).
pub const MOVE_MASK: u32 = 0x0201_1134;
/// The slide on steep ground (0x006B6880): it grows by 5 a second up to 20, moves the creature once past 0.01, and on
/// ground it may stand on it falls by 1 - 3 dt, held to 0.1..0.9.
const SLIDE_GROWTH: f32 = 5.0;
const SLIDE_MOST: f32 = 20.0;
const SLIDE_LEAST: f32 = 0.01;
const SLIDE_DECAY: f32 = 3.0;
/// VANILLA (1): what is left of a way is slid along a surface only while it is shorter than this.
const SLIDE_SHORTER_THAN: f32 = 0.5;
/// Up is z.
const UP: [f32; 3] = [0.0, 0.0, 1.0];

/// What a sweep met: where along the motion, the surface's normal there (toward the capsule), the touch's place, and
/// whether it was another controller.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    pub t: f32,
    pub normal: [f32; 3],
    pub point: [f32; 3],
    pub controller: bool,
}

/// The world a controller is swept through: the earliest touch of a vertical capsule (from `p0` up `height`, of
/// `radius`) moved by `motion`, none where it meets nothing.
pub trait Scene {
    fn sweep(&self, p0: [f32; 3], height: f32, radius: f32, motion: [f32; 3]) -> Option<Touch>;
}

/// A controller's capsule (`SweptCapsule`): its centre, its radius and the height between its caps' centres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volume {
    pub centre: [f32; 3],
    pub radius: f32,
    pub height: f32,
}

impl Volume {
    /// From the centre to the capsule's lowest point (`mHalfHeight`).
    fn half_height(&self) -> f32 {
        self.height * 0.5 + self.radius
    }

    /// The lower end of its segment.
    fn p0(&self) -> [f32; 3] {
        [self.centre[0], self.centre[1], self.centre[2] - self.height * 0.5]
    }
}

/// `PxControllerCollisionFlags`: which ways a move met something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub sides: bool,
    pub up: bool,
    pub down: bool,
}

fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn scale(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn magnitude(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}
/// `PxVec3::normalize`: a nil vector stays nil.
fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = magnitude(a);
    if l > 0.0 { scale(a, 1.0 / l) } else { a }
}
fn is_zero(a: [f32; 3]) -> bool {
    a == [0.0; 3]
}

/// `decomposeVector` (`CctUtils.h`): `dir`'s part along `normal` and the rest.
fn decompose_vector(dir: [f32; 3], normal: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let normal_compo = scale(normal, dot(dir, normal));
    (normal_compo, sub(dir, normal_compo))
}

/// `testSlope` (`CctUtils.h`): ground too steep to stand on.
fn test_slope(normal: [f32; 3], slope_limit: f32) -> bool {
    let dp = dot(normal, UP);
    (0.0..slope_limit).contains(&dp)
}

/// `collisionResponse` with no bump and a friction of 1: the new target, the way left turned along the surface.
/// VANILLA (1): only while the way left is under half a metre.
fn collision_response(
    target: [f32; 3],
    current: [f32; 3],
    current_dir: [f32; 3],
    hit_normal: [f32; 3],
    normalize_it: bool,
) -> [f32; 3] {
    // computeReflexionVector, then decomposeVector.
    let reflect = normalize(sub(current_dir, scale(hit_normal, 2.0 * dot(current_dir, hit_normal))));
    let (_, mut tangent_compo) = decompose_vector(reflect, hit_normal);
    let amplitude = magnitude(sub(target, current));
    if amplitude >= SLIDE_SHORTER_THAN {
        return current;
    }
    if normalize_it {
        tangent_compo = normalize(tangent_compo);
    }
    add(current, scale(tangent_compo, amplitude))
}

/// Which pass a sweep is (`SweepPass`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SweepPass {
    Up,
    Side,
    Down,
}

/// The sweep test's state over one move (`SweepTest`'s flags and contact).
#[derive(Clone, Copy, Debug, Default)]
pub struct SweepTest {
    /// `STF_WALK_EXPERIMENT`: the second run, no up pass, the normals met laid level.
    walk_experiment: bool,
    /// `STF_NORMALIZE_RESPONSE`.
    normalize_response: bool,
    /// `STF_HIT_NON_WALKABLE`: the move is run again.
    hit_non_walkable: bool,
    /// `STF_VALIDATE_TRIANGLE_DOWN` and `mContactNormalDownPass`: the fall met something that is not a controller.
    validate_triangle_down: bool,
    contact_normal_down_pass: [f32; 3],
    /// `mContactPointHeight`.
    contact_point_height: f32,
}

impl SweepTest {
    /// `SweepTest::doSweepTest`: the volume taken along `direction` in at most `max_iter` sweeps; whether it moved, and
    /// how many things it met.
    fn do_sweep_test(
        &mut self,
        scene: &dyn Scene,
        volume: &mut Volume,
        direction: [f32; 3],
        mut max_iter: u32,
        min_dist: f32,
        pass: SweepPass,
    ) -> (bool, u32) {
        if is_zero(direction) {
            return (false, 0);
        }
        let mut has_moved = false;
        let mut current_position = volume.centre;
        let mut target_orientation = add(current_position, direction);
        let mut nb_collisions = 0u32;
        while max_iter > 0 {
            max_iter -= 1;
            let mut current_direction = sub(target_orientation, current_position);
            let length = magnitude(current_direction);
            // VANILLA (8): the pass ends under the least distance (PhysX 5: at it too).
            if length < min_dist {
                break;
            }
            current_direction = scale(current_direction, 1.0 / length);
            // "If velocity is against the original velocity, stop dead to avoid tiny oscillations in sloping corners."
            if dot(current_direction, direction) <= 0.0 {
                break;
            }
            has_moved = true;
            let reach = length + SKIN;
            let probe = Volume {
                centre: current_position,
                ..*volume
            };
            let Some(contact) = scene.sweep(
                probe.p0(),
                volume.height,
                volume.radius,
                scale(current_direction, reach),
            ) else {
                current_position = target_orientation;
                break;
            };
            if contact.controller {
                // VANILLA (6): the fall's first touch of another controller gives nine more sweeps, to slide off it.
                if pass == SweepPass::Down && nb_collisions == 0 {
                    max_iter += MORE_ON_A_CONTROLLER;
                }
            } else if pass == SweepPass::Down {
                // VANILLA (4): any touch but a controller's, its own normal.
                self.validate_triangle_down = true;
                self.contact_normal_down_pass = contact.normal;
            }
            nb_collisions += 1;
            self.contact_point_height = dot(contact.point, UP);
            let distance = contact.t * reach;
            if distance > SKIN {
                current_position = add(current_position, scale(current_direction, distance - SKIN));
            }
            let mut world_normal = contact.normal;
            if self.walk_experiment {
                // "Make sure the auto-step doesn't bypass this": the normal's up part cancelled.
                let (_, tangent_compo) = decompose_vector(world_normal, UP);
                world_normal = normalize(tangent_compo);
            }
            target_orientation = collision_response(
                target_orientation,
                current_position,
                current_direction,
                world_normal,
                self.normalize_response,
            );
        }
        volume.centre = current_position;
        (has_moved, nb_collisions)
    }

    /// `SweepTest::moveCharacter`; none where it stopped for the second run (its flags unwritten).
    fn move_character(
        &mut self,
        scene: &dyn Scene,
        volume: &mut Volume,
        direction: [f32; 3],
        step_offset: f32,
        min_dist: f32,
        constrained_climbing_mode: bool,
    ) -> Option<Flags> {
        self.hit_non_walkable = false;
        let mut collision_flags = Flags::default();
        let mut step_offset = step_offset;
        let original_height = dot(volume.centre, UP);
        let original_bottom_point = original_height - volume.half_height();
        let dir_dot_up = dot(direction, UP);
        if dir_dot_up > 0.0 {
            step_offset = 0.0;
        }
        let (normal_compo, side_vector) = decompose_vector(direction, UP);
        let (mut up_vector, mut down_vector) = if dir_dot_up <= 0.0 {
            ([0.0; 3], normal_compo)
        } else {
            (normal_compo, [0.0; 3])
        };
        let side_vector_is_zero = is_zero(side_vector);
        if !side_vector_is_zero {
            up_vector = add(up_vector, scale(UP, step_offset));
        }
        // Up pass. VANILLA (2): ten sweeps.
        if !self.walk_experiment {
            let (moved, nb) = self.do_sweep_test(scene, volume, up_vector, MAX_ITER, min_dist, SweepPass::Up);
            if moved && nb > 0 {
                collision_flags.up = true;
                // Clamp the step offset so as not to undo more than was done.
                let delta = dot(volume.centre, UP) - original_height;
                if delta < step_offset {
                    step_offset = delta;
                }
            }
        }
        // Side pass.
        let (moved, nb) = self.do_sweep_test(scene, volume, side_vector, MAX_ITER, min_dist, SweepPass::Side);
        if moved && nb > 0 {
            collision_flags.sides = true;
        }
        // Down pass: the artificial up motion undone. VANILLA (5): in the walk experiment too.
        if !side_vector_is_zero {
            down_vector = sub(down_vector, scale(UP, step_offset));
        }
        self.validate_triangle_down = false;
        let (moved, nb) = self.do_sweep_test(scene, volume, down_vector, 1, min_dist, SweepPass::Down);
        if moved && nb > 0 {
            if dir_dot_up <= 0.0 {
                collision_flags.down = true;
            }
            // VANILLA (3): constrained climbing by the height of what was met alone.
            if constrained_climbing_mode && self.contact_point_height > original_bottom_point + step_offset {
                self.hit_non_walkable = true;
                if !self.walk_experiment {
                    return None;
                }
            }
        }
        // Another down pass where the fall landed on ground too steep. VANILLA (4): any height.
        if self.validate_triangle_down && dir_dot_up <= 0.0 && test_slope(self.contact_normal_down_pass, SLOPE_LIMIT) {
            self.hit_non_walkable = true;
            if !self.walk_experiment {
                return None;
            }
            // The walk experiment's recovery: back down by what was climbed and the fall.
            self.normalize_response = true;
            let tmp = dot(volume.centre, UP);
            let delta = if tmp > original_height {
                tmp - original_height
            } else {
                0.0
            } + dir_dot_up.abs();
            let recover = delta;
            let md = if recover < min_dist {
                recover / MAX_ITER as f32
            } else {
                min_dist
            };
            self.do_sweep_test(scene, volume, scale(UP, -recover), MAX_ITER, md, SweepPass::Up);
            self.normalize_response = false;
        }
        Some(collision_flags)
    }
}

/// `Controller::move`'s core: the move, and where it hit something it may not walk on, the same move again from the
/// start in the walk experiment.
pub fn move_controller(
    scene: &dyn Scene,
    volume: &mut Volume,
    direction: [f32; 3],
    step_offset: f32,
    min_dist: f32,
    constrained: bool,
) -> Flags {
    let backup = volume.centre;
    let mut cct = SweepTest::default();
    let flags = cct.move_character(scene, volume, direction, step_offset, min_dist, constrained);
    if !cct.hit_non_walkable {
        return flags.unwrap_or_default();
    }
    cct.walk_experiment = true;
    volume.centre = backup;
    cct.move_character(scene, volume, direction, step_offset, min_dist, constrained)
        .unwrap_or_default()
}

/// The slide a creature carries on a slope too steep to stand on (`creature+0x788`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slide(pub f32);

/// What one frame's move left: the capsule's feet, and whether it stands on something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stepped {
    pub feet: [f32; 3],
    pub grounded: bool,
    pub flags: Flags,
}

/// One frame of a walking creature's controller (0x006B6880, then 0x006B2220's read back): from the capsule's feet at
/// `feet`, toward `to` (the step's x and y), with the ground's normal under the creature (its cached GroundHeight,
/// 0x006954C0), `dt` seconds.
/// - On ground steeper than the slope limit the slide grows and, once it moves, pushes the step down the slope: along
///   the normal's level part, made a unit, at the slide times dt; elsewhere it dies away.
/// - The move is the step and the fall, constrained climbing; one that met something overhead is moved again from where
///   it began with no step.
/// - The feet are the capsule's centre less its height over them (`above`).
pub fn step(
    scene: &dyn Scene,
    feet: [f32; 3],
    to: [f32; 2],
    above: f32,
    radius: f32,
    height: f32,
    ground_normal: [f32; 3],
    slide: &mut Slide,
    dt: f32,
) -> Stepped {
    let way = displacement(feet, to, ground_normal, slide, dt);
    let start = Volume {
        centre: [feet[0], feet[1], feet[2] + above],
        radius,
        height,
    };
    let mut volume = start;
    let mut flags = move_controller(scene, &mut volume, way, STEP_OFFSET, MIN_DIST, true);
    if flags.up {
        volume = start;
        flags = move_controller(scene, &mut volume, way, 0.0, MIN_DIST, true);
    }
    Stepped {
        feet: [volume.centre[0], volume.centre[1], volume.centre[2] - above],
        grounded: flags.down,
        flags,
    }
}

/// The game's per-frame displacement/slide state (0x006B6880), outside either physics-controller implementation.
pub fn displacement(feet: [f32; 3], to: [f32; 2], ground_normal: [f32; 3], slide: &mut Slide, dt: f32) -> [f32; 3] {
    let mut way = [to[0] - feet[0], to[1] - feet[1], FALL];
    if ground_normal[2] < SLOPE_LIMIT {
        slide.0 = (slide.0 + dt * SLIDE_GROWTH).min(SLIDE_MOST);
        if slide.0 > SLIDE_LEAST {
            let downhill = normalize([ground_normal[0], ground_normal[1], 0.0]);
            way[0] += downhill[0] * slide.0 * dt;
            way[1] += downhill[1] * slide.0 * dt;
        }
    } else {
        slide.0 *= (1.0 - dt * SLIDE_DECAY).clamp(0.1, 0.9);
    }
    way
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Planes and vertical capsules, swept exactly: a sphere-swept capsule against a plane is its lowest point along the
    /// plane's normal.
    struct Planes {
        /// (a point on it, its unit normal), solid on the side away from the normal.
        planes: Vec<([f32; 3], [f32; 3])>,
        /// Other controllers: (p0, height, radius).
        capsules: Vec<([f32; 3], f32, f32)>,
    }

    impl Scene for Planes {
        fn sweep(&self, p0: [f32; 3], height: f32, radius: f32, motion: [f32; 3]) -> Option<Touch> {
            let mut best: Option<Touch> = None;
            let p1 = [p0[0], p0[1], p0[2] + height];
            for (at, n) in &self.planes {
                // The capsule's point deepest along -n.
                let end = if n[2] >= 0.0 { p0 } else { p1 };
                let lowest = sub(end, scale(*n, radius));
                let d0 = dot(sub(lowest, *at), *n);
                let toward = dot(motion, *n);
                let t = if d0 <= 0.0 {
                    0.0
                } else if toward < 0.0 {
                    d0 / -toward
                } else {
                    continue;
                };
                if t > 1.0 {
                    continue;
                }
                let point = add(lowest, scale(motion, t));
                if best.is_none_or(|b| t < b.t) {
                    best = Some(Touch {
                        t,
                        normal: *n,
                        point,
                        controller: false,
                    });
                }
            }
            for (q0, h, r) in &self.capsules {
                // Vertical capsules moved level: their xy discs meet when the centres come within the radii's sum
                // (their spans overlapping in z, as they do here).
                let rel = [p0[0] - q0[0], p0[1] - q0[1]];
                let m = [motion[0], motion[1]];
                let sum = radius + r;
                let a = m[0] * m[0] + m[1] * m[1];
                let b = 2.0 * (rel[0] * m[0] + rel[1] * m[1]);
                let c = rel[0] * rel[0] + rel[1] * rel[1] - sum * sum;
                let spans = p0[2] <= q0[2] + h + 2.0 * sum && q0[2] <= p0[2] + height + 2.0 * sum;
                if !spans || a == 0.0 {
                    continue;
                }
                let disc = b * b - 4.0 * a * c;
                if disc < 0.0 {
                    continue;
                }
                let t = ((-b - disc.sqrt()) / (2.0 * a)).max(0.0);
                if t > 1.0 || (c > 0.0 && b >= 0.0) {
                    continue;
                }
                let at = [p0[0] + m[0] * t, p0[1] + m[1] * t];
                let n = normalize([at[0] - q0[0], at[1] - q0[1], 0.0]);
                let point = [at[0] - n[0] * radius, at[1] - n[1] * radius, p0[2]];
                if best.is_none_or(|bt| t < bt.t) {
                    best = Some(Touch {
                        t,
                        normal: n,
                        point,
                        controller: true,
                    });
                }
            }
            best
        }
    }

    fn floor() -> ([f32; 3], [f32; 3]) {
        ([0.0, 0.0, 0.0], [0.0, 0.0, 1.0])
    }

    // A hero's capsule: radius 0.3, cylinder 0.9, centre 0.85 over the feet (paragon_script::Controller::new(1.7, 0.5)).
    const RADIUS: f32 = 0.3;
    const HEIGHT: f32 = 0.9;
    const ABOVE: f32 = 0.85;

    /// Walked toward `to` as the host's mover gives each frame its step (walk.rs): 0.1 m from where the feet are.
    fn walk(scene: &Planes, from: [f32; 3], to: [f32; 2], frames: u32) -> [f32; 3] {
        let mut feet = from;
        let mut slide = Slide::default();
        for _ in 0..frames {
            let way = [to[0] - feet[0], to[1] - feet[1]];
            let left = way[0].hypot(way[1]);
            let pace = left.min(0.1);
            let next = if left > 0.0 {
                [feet[0] + way[0] / left * pace, feet[1] + way[1] / left * pace]
            } else {
                [feet[0], feet[1]]
            };
            feet = step(
                scene,
                feet,
                next,
                ABOVE,
                RADIUS,
                HEIGHT,
                [0.0, 0.0, 1.0],
                &mut slide,
                1.0 / 30.0,
            )
            .feet;
        }
        feet
    }

    #[test]
    fn on_a_floor_the_feet_rest_on_it_and_the_step_is_taken_whole() {
        let scene = Planes {
            planes: vec![floor()],
            capsules: vec![],
        };
        let s = step(
            &scene,
            [0.0, 0.0, 0.0],
            [0.1, 0.0],
            ABOVE,
            RADIUS,
            HEIGHT,
            [0.0, 0.0, 1.0],
            &mut Slide::default(),
            0.033,
        );
        assert!(s.grounded);
        assert!((s.feet[0] - 0.1).abs() < 1e-4 && s.feet[1].abs() < 1e-5, "{:?}", s.feet);
        // The skin's gap: the capsule's bottom 0.1 over the floor puts the feet on it.
        assert!(s.feet[2].abs() < 1e-4, "{:?}", s.feet);
    }

    #[test]
    fn a_wall_across_the_way_stops_the_walker_a_skin_short() {
        // A wall at x = 1, facing -x.
        let scene = Planes {
            planes: vec![floor(), ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0])],
            capsules: vec![],
        };
        let feet = walk(&scene, [0.0, 0.0, 0.0], [3.0, 0.0], 30);
        // Its side stops the skin's 0.1 short of the wall: the centre at 1 - 0.3 - 0.1.
        assert!((feet[0] - 0.6).abs() < 0.01, "{feet:?}");
        assert!(feet[2].abs() < 1e-3, "{feet:?}");
    }

    #[test]
    fn a_wall_met_aslant_is_slid_along() {
        let scene = Planes {
            planes: vec![floor(), ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0])],
            capsules: vec![],
        };
        // Toward (3, 3) from the origin, 45 degrees into the wall: it slides along it in y.
        let feet = walk(&scene, [0.0, 0.0, 0.0], [3.0, 3.0], 60);
        // Met aslant, the skin is kept along the way: 0.1 cos 45 from the wall.
        assert!(
            (feet[0] - (0.7 - SKIN * std::f32::consts::FRAC_1_SQRT_2)).abs() < 0.005,
            "{feet:?}"
        );
        assert!(feet[1] > 2.0, "slid along the wall: {feet:?}");
    }

    #[test]
    fn a_way_left_of_half_a_metre_or_more_is_not_slid() {
        // One frame's step of 1.5 m each way against the wall: the 1.2 m left past the touch is dropped, not slid
        // (VANILLA 1).
        let scene = Planes {
            planes: vec![floor(), ([1.0, 0.0, 0.0], [-1.0, 0.0, 0.0])],
            capsules: vec![],
        };
        let s = step(
            &scene,
            [0.0, 0.0, 0.0],
            [1.5, 1.5],
            ABOVE,
            RADIUS,
            HEIGHT,
            [0.0, 0.0, 1.0],
            &mut Slide::default(),
            0.033,
        );
        assert!(s.flags.sides);
        // The touch is 0.7 sqrt 2 along the way; the capsule stops the skin short of it, along the way.
        let along = (0.7 * 2f32.sqrt() - SKIN) / 2f32.sqrt();
        assert!(
            (s.feet[0] - along).abs() < 0.005 && (s.feet[1] - along).abs() < 0.005,
            "{:?}",
            s.feet
        );
    }

    #[test]
    fn another_controller_stops_the_walker() {
        // A creature standing at (2, 0): radius 0.3, its p0 0.4 over the floor.
        let scene = Planes {
            planes: vec![floor()],
            capsules: vec![([2.0, 0.0, 0.4], HEIGHT, RADIUS)],
        };
        let feet = walk(&scene, [0.0, 0.0, 0.0], [4.0, 0.0], 40);
        // Head on: stopped the skin short of the radii's sum, 2 - 0.6 - 0.1.
        assert!((feet[0] - 1.3).abs() < 0.02, "{feet:?}");
    }

    #[test]
    fn a_slope_steeper_than_sixty_degrees_is_not_walked_up() {
        // A slope of 70 degrees rising toward +x from x = 0.5, and a floor before it.
        let angle = 70f32.to_radians();
        let n = [-angle.sin(), 0.0, angle.cos()];
        let scene = Planes {
            planes: vec![floor(), ([0.5, 0.0, 0.0], n)],
            capsules: vec![],
        };
        let feet = walk(&scene, [0.0, 0.0, 0.0], [3.0, 0.0], 60);
        assert!(feet[2] < 0.15, "climbed the steep slope: {feet:?}");
        // A slope of 30 degrees is walked up.
        let angle = 30f32.to_radians();
        let n = [-angle.sin(), 0.0, angle.cos()];
        let scene = Planes {
            planes: vec![floor(), ([0.5, 0.0, 0.0], n)],
            capsules: vec![],
        };
        let feet = walk(&scene, [0.0, 0.0, 0.0], [3.0, 0.0], 60);
        assert!(feet[2] > 0.8, "did not climb the gentle slope: {feet:?}");
    }

    #[test]
    fn with_nothing_under_it_the_capsule_is_not_grounded() {
        let scene = Planes {
            planes: vec![],
            capsules: vec![],
        };
        let s = step(
            &scene,
            [0.0, 0.0, 5.0],
            [0.1, 0.0],
            ABOVE,
            RADIUS,
            HEIGHT,
            [0.0, 0.0, 1.0],
            &mut Slide::default(),
            0.033,
        );
        assert!(!s.grounded);
    }

    #[test]
    fn on_steep_ground_the_slide_grows_and_pushes_downhill() {
        let scene = Planes {
            planes: vec![floor()],
            capsules: vec![],
        };
        let mut slide = Slide::default();
        // Ground leaning toward +x (its level part points downhill).
        let n = normalize([0.9, 0.0, 0.3]);
        let s = step(
            &scene,
            [0.0, 0.0, 0.0],
            [0.0, 0.0],
            ABOVE,
            RADIUS,
            HEIGHT,
            n,
            &mut slide,
            0.1,
        );
        assert!((slide.0 - 0.5).abs() < 1e-6);
        assert!((s.feet[0] - 0.05).abs() < 1e-4, "{:?}", s.feet);
        // On level ground it decays by 1 - 3 dt (0.7 at 0.1 s).
        step(
            &scene,
            s.feet,
            [s.feet[0], s.feet[1]],
            ABOVE,
            RADIUS,
            HEIGHT,
            [0.0, 0.0, 1.0],
            &mut slide,
            0.1,
        );
        assert!((slide.0 - 0.35).abs() < 1e-6);
    }
}
