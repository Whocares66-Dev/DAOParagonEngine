//! One step of an emitter (`Sprite<SpriteParticle>`'s update, 0x00552CF0, which the ribbon shares): its particles carried
//! with its inheritance frame, moved, aged and killed, and the step's births. A physics emitter's particles are swept
//! spheres here (0x00554080, 0x00554220).

use super::birth::{birth, sample_shape};
use super::blueprint::{AgeKey, Emitter};
use super::fill::evaluate_age_map;
use super::sim::{
    EmitterSim, Lcg, Live, NodeFrame, Particle, ParticleScene, Pose, Ribbon, is_mesh_emitter, is_ribbon, life_share,
};
use super::splats::{spawn_splat, update_splats};
use super::{SpawnRates, apply_movement_spread, compute_spawn_count, on_contact, register_physics};
use crate::math::{Quat, Vec3};
use crate::rendering::mesh_particle::{
    MESH_PARTICLE_EVERYWHERE, MESH_PARTICLE_FALL, MESH_PARTICLE_FALL_ACROSS, MESH_PARTICLE_HALF, MeshParticleTarget,
    mesh_particle_update, mesh_particle_update_carries, mesh_particle_update_spin_and_movement_spread,
};
use crate::rendering::particle_orientation::{Axes, Eye, sprite_particle_update_orientation};
use crate::rendering::particle_pull::{squared_length_x87, target_pull_direction};

/// A sprite emitter's most particles: its index buffer's 256 quads (0x00552AFE).
/// The fall a physics particle is given: the magnitude `SpriteParticle::Update` (0x0057BF30) applies to its particles
/// (-9.8 m/s^2). The physics scene's own gravity is the PhysX scene's, whose value the exe's reads
/// do not show; the particle's is taken as this one.
const PARTICLE_GRAVITY: f32 = 9.8;
const MOST_PARTICLES: usize = 256;

/// A ribbon holds at most 255 particles: a ring of 256 whose spawn is dropped when full.
const MOST_LINKED: usize = 255;

/// The radius a physics particle's sphere is given by its emitter's fill (`SetActorRadius` 0x00553FB0, called at 0x00551908
/// by `FillQuadsStandardVertex` 0x00551450): the larger of its two half-extents, the age map's scales at its share of life
/// times the live scale X and Y and its size, with the object's scale once (the fill's corners take it twice); a tangent
/// material's fill (`FillQuadsTangentVertex` 0x00551990, at 0x00551EFE) takes no object's scale (`actor_radius_scale`). The
/// next step's sweep uses it, so it is read here at the age the fill saw.
pub fn set_actor_radius(age_map: &[AgeKey], live: &Live, p: &Particle, scale: f32) -> f32 {
    let (_, sa, sb) = evaluate_age_map(age_map, life_share(p));
    (sa.abs() * live.scale_x.abs()).max(sb.abs() * live.scale_y.abs()) * p.size.abs() * scale
}

/// The object's scale a physics particle's sphere takes, by its emitter's fill: once from `FillQuadsStandardVertex`
/// (0x00551908), not at all from `FillQuadsTangentVertex` (0x00551990), whose radius is the larger of the age map's two
/// scales alone (0x00551E98-0x00551EFE).
pub fn actor_radius_scale(tangents: bool, scale: f32) -> f32 {
    if tangents { 1.0 } else { scale }
}

/// The step a sprite's carry with its inheritance frame must be over: the float 1e-6 at 0x00AFA63C, which
/// `SpriteParticle::Update` (0x0057BF30) compares its `dt` with first (`FCOMP` at 0x0057BF55).
pub const SPRITE_CARRY_STEP: f32 = 1e-6;

/// `SpriteParticle::Update` (0x0057BF30) from 0x0057BFCE, after the carry with the emitter's frame (the emitter's step,
/// gated by [`SPRITE_CARRY_STEP`]): `acceleration` (params +0x24) along the velocity and `world_acceleration` (+0xA0)
/// into the velocity, the position moved by the new velocity and half the change, then the fall (`gravity`, +0x28)
/// between the age less `dt` and the age, then, with a target (params byte +1 bit 0x40), the pull toward it and its hit
/// test. The params are the mesh particle's (+0x50, +0x60, +0x64, byte +2 bit 1), so the target is a
/// [`MeshParticleTarget`]; its half, fall and radius -1 are the same constants.
pub fn sprite_particle_update(
    position: &mut Vec3,
    velocity: &mut Vec3,
    age: &mut f32,
    acceleration: f32,
    world_acceleration: Vec3,
    gravity: f32,
    target: Option<MeshParticleTarget>,
    dt: f32,
) {
    // 0x0057BFCE-0x0057BFF3: a dt, and half of it, each a float.
    let ad = acceleration * dt;
    let half_ad = (MESH_PARTICLE_HALF * f64::from(ad)) as f32;
    // 0x0057BFF7-0x0057C035: the world acceleration's step, and its half.
    let world = world_acceleration * dt;
    let half = |c: f32| (MESH_PARTICLE_HALF * f64::from(c)) as f32;
    let half_world = Vec3::new(half(world.x), half(world.y), half(world.z));
    let v = *velocity;
    // 0x0057C04D-0x0057C096: v + v a dt, then the world's step (two ADDPS).
    let new_v = (v + v * ad) + world;
    // 0x0057C078-0x0057C0AF: the half change, v (a dt / 2) + the world's half step.
    let half_dv = v * half_ad + half_world;
    // 0x0057C0B4-0x0057C118: the position moved by (v' + half change x dt) x dt.
    let moved = *position + (new_v + half_dv * dt) * dt;
    *velocity = new_v;
    // 0x0057C105-0x0057C150: the fall, (t^2 - (t - dt)^2) / 2 x -9.8 x gravity on the x87, t - dt rounded to a float,
    // added with a 0 x and y.
    let t = f64::from(*age);
    let before = f64::from(*age - dt);
    let fall = ((t * t - before * before) * MESH_PARTICLE_HALF * MESH_PARTICLE_FALL * f64::from(gravity)) as f32;
    *position = Vec3::new(
        moved.x + MESH_PARTICLE_FALL_ACROSS,
        moved.y + MESH_PARTICLE_FALL_ACROSS,
        moved.z + fall,
    );
    let Some(target) = target else {
        return; // JZ at 0x0057C157
    };
    // 0x0057C15D-0x0057C185: the squared distance, a float.
    let d = target.position - *position;
    let squared = squared_length_x87(d);
    let direction = target_pull_direction(d, *velocity);
    // 0x0057C1C1-0x0057C2C3: radius -1 pulls by the attraction times dt; any other only with its square (a float) over
    // the squared distance (`TEST AH, 0x41` / `JNZ` at 0x0057C24E: at it, under it or a NaN, none), falling off linearly
    // to it on the x87. The exe's falloff takes the distance as `Math::FastSqrtNoRefine` (0x0053CA20: 0 at or under 0,
    // else x times a bare `RSQRTSS`) and the radius' reciprocal as `RCPSS` with one Newton step (0x0057C264-0x0057C28B,
    // rounded to a float): the exact values are used here, as for the direction's.
    let pull = if target.radius == MESH_PARTICLE_EVERYWHERE {
        Some(target.attraction * dt)
    } else if squared < target.radius * target.radius {
        let inverse = 1.0 / target.radius;
        let share = 1.0 - f64::from(squared.sqrt()) * f64::from(inverse);
        Some((share * f64::from(target.attraction) * f64::from(dt)) as f32)
    } else {
        None
    };
    // 0x0057C2CB-0x0057C2D6: the position moved by the pull, each component the direction times the pull, a float.
    if let Some(s) = pull {
        *position += direction * s;
    }
    // 0x0057C2D9-0x0057C31E: a hit is the squared distance under the velocity's squared length (a float) times dt^2 (a
    // float) on the x87; the particle is then aged -1.
    if target.kill_when_hit {
        let speed_squared = squared_length_x87(*velocity);
        let dt_squared = dt * dt;
        if f64::from(squared) < f64::from(speed_squared) * f64::from(dt_squared) {
            *age = MESH_PARTICLE_EVERYWHERE;
        }
    }
}

/// One step of an emitter (`Sprite<SpriteParticle>`'s update, 0x00552CF0, which the ribbon shares):
/// its particles carried with its inheritance frame, moved, aged and killed (0x005528E0,
/// 0x0057BF30; a ribbon's 0x00584C20), then the step's births (0x0053EC80; 0x00552AF0, a
/// ribbon's 0x00584A90). `orientation` is the emitter's object's (`Object::GetOrientation` 0x0054F720), which an
/// object-space world axis acceleration is turned by.
///
/// A mesh emitter's step is `ObjectNodeEmitterMesh<MeshParticle>::Update` 0x00583F80's: the same ageing and swap-last
/// kill (0x00584340-0x005843D1), motion (0x005843EC, 0x0058440A), spawn count (0x00584451) and births, on the move at a
/// draw over 32767 (0x00584610-0x005846B0) or on the bound shapes by volume (0x005844A3-0x005845EE), but with no world
/// axis acceleration and its frame moved only with a flipbook type (below). Its emit bit and gate are the caller's.
///
/// Left of the mesh emitter's update: the one-time reset while +0x4DC is set (0x00583F91-0x00583FBF), the state an
/// `EmitterSim` is made in; the unit and camera vectors gathered for `BuildUpdateContext` (0x00584082-0x005841D1), which
/// the fill reads as its `Eye`; `SetCapacity(0x100)` (0x0058446E-0x00584477), storage only; `Stub::NoOp` on a dead slot
/// (0x005843B8); its own seed (0x00C32230, 0x00584610), one shared `Lcg` giving the distributions, not the sequence; the
/// first shape of each bound actor's list (0x005844DE-0x005844FE), a `WorldShape` being one shape; the time scale the
/// frame's delta is multiplied by (0x0058404D-0x0058407C), which the caller's step carries; and the frame's scale, the
/// graphics singleton's +0x3C (0x00584300) where this takes the step and rows times columns unguarded where this takes at
/// least 1: no reader of a mesh particle's frame is read (`draw_mesh_particles`).
///
/// A ribbon's `UpdateParticles` 0x00584C20 never calls `UpdateSplats` 0x005411B0, and this step calls it for every emitter.
/// That is left: a ribbon holds no splat to age. Only 0x005523E0 and 0x005528E0 call `SpawnSplat` 0x005405E0, and the
/// ribbon's class comes from the standard maker alone (0x005609E0, through 0x005600E0), never the physics one.
pub fn step_emitter(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    h: f32,
    previous: NodeFrame,
    now: NodeFrame,
    previous_frame: Pose,
    frame: Pose,
    orientation: Quat,
    target: Option<Vec3>,
    emit: bool,
    ground: Option<&dyn ParticleScene>,
    scale: f32,
    random: &mut Lcg,
    eye: &Eye,
) {
    step_emitter_over(
        sim,
        emitter,
        h,
        previous,
        now,
        previous_frame,
        frame,
        orientation,
        target,
        emit,
        ground,
        scale,
        random,
        None,
        eye,
    );
}

/// [`step_emitter`] that ages, kills and moves only the first `updated` particles, where it is given: the count the mesh
/// emitter's update reads once before its steps (`ObjectNodeEmitterMesh<MeshParticle>::Update` 0x00583F80, `+0x504` at
/// 0x005841D8), less one for each death (0x005843CC), written back for the call's next step, so across a presimulation's
/// steps a particle born in one is not updated by the later ones. A dead one's slot takes the array's last particle, born
/// in the call or not, which is then updated in its place (0x00584375-0x005843C9). Without it every particle is updated,
/// as in a call of one step. Not a ribbon's (a mesh emitter is none, [`is_ribbon`]).
pub fn step_emitter_over(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    h: f32,
    previous: NodeFrame,
    now: NodeFrame,
    previous_frame: Pose,
    frame: Pose,
    orientation: Quat,
    target: Option<Vec3>,
    emit: bool,
    ground: Option<&dyn ParticleScene>,
    scale: f32,
    random: &mut Lcg,
    updated: Option<&mut usize>,
    eye: &Eye,
) {
    if h <= 0.0 {
        return;
    }
    let live = sim.live.clone();
    let linked = is_ribbon(emitter);
    if linked && sim.ribbon.is_none() {
        sim.ribbon = Some(Ribbon {
            frame: if emitter.flipbook_random_start_frame {
                random.u()
            } else {
                0.0
            },
            uv_count: -1,
        });
    }
    // Carried with the frame (0x00542440, 0x0053EBC0): p = R_now R_prev^-1 (p - prev) + now. A mesh particle's carry is
    // its own update's first work, and only on a step over 1e-6 s (MeshParticle::Update 0x005AC5F5-0x005AC612).
    let sprite = emitter.mesh_particle_model.is_empty();
    let inherits = emitter.particle_inheritance != 0 && !emitter.inherit_velocity_instead_of_pos;
    let carries = if sprite {
        // `SpriteParticle::Update` (0x0057BF30) carries only with the context's inheritance byte (+0x40, 0x0057BF42) and a
        // step over [`SPRITE_CARRY_STEP`] (`FCOMP` at 0x0057BF55): at or under it, none.
        inherits && h > SPRITE_CARRY_STEP
    } else {
        mesh_particle_update_carries(inherits, h)
    };
    if carries {
        // `SpriteParticle::Update` (0x0057BF30) takes the frame's place the step before off the particle's, turns that and
        // the velocity by the conjugate of the orientation the step before and then by this step's
        // (`Quaternion::RotateTwoVectors` twice, the context's +0x80 and +0x70), and adds this step's place (+0x50): no scale.
        let back = previous_frame.orientation.conjugate();
        let turned = |v: Vec3| frame.orientation.rotate(back.rotate(v));
        for p in &mut sim.particles {
            p.position = turned(p.position - previous_frame.position) + frame.position;
            p.velocity = turned(p.velocity);
            p.body = turned(p.body);
        }
    }
    // The node's turned unit x and y, which the birth's spreads turn about: `Quaternion::GetXAxis` (0x004CBCE0) and
    // `GetYAxis` (0x004CBD30) of its orientation (+0x490).
    let x_axis = now.orientation.x_axis();
    let y_axis = now.orientation.y_axis();
    // An object-space acceleration (+0x3C0, the flag +0x331 bit 0x20) is turned each step by the object's orientation alone,
    // no scale, into +0x3D0 (0x00553074-0x005530BE: `Object::GetOrientation` 0x0054F720, `Quaternion::RotateVector`
    // 0x004CB6D0).
    // A mesh emitter's update (`ObjectNodeEmitterMesh<MeshParticle>::Update` 0x00583F80) writes no +0x3D0: its particles'
    // update reads it (`MeshParticle::Update` 0x005AC5E0, params +0xA0 with the params at +0x330, 0x005843DB) as the node's
    // constructor left it, 0 (`EmitterParameters` 0x0053E280, 0x0053E2C0), the maker copying the blueprint's into +0x3C0
    // alone (0x00560AEC); only the sprite's update (0x00553074-0x005530BE) and the physics emitter's (0x00553844-0x0055388E)
    // fill +0x3D0 from +0x3C0.
    let mesh = is_mesh_emitter(emitter);
    let acceleration = if mesh {
        Vec3::ZERO
    } else if emitter.object_space_acceleration {
        orientation.rotate(live.world_acceleration)
    } else {
        live.world_acceleration
    };
    // A particle's flipbook moves on only with a flipbook type (0x00552400, 0x00552904; a mesh particle's 0x005842D6,
    // after its update at 0x0058440F): none leaves its frame. The divisor is the rows times the columns as they are, a 32
    // bit product (0x0055290D-0x0055293A; the physics emitter's, 0x00552409-0x00552436), unclamped: a sheet with none
    // divides by 0.
    let particle_fps_step = if emitter.flipbook_type != 0 {
        emitter.flipbook_frames_per_second * h / emitter.flipbook_rows.wrapping_mul(emitter.flipbook_columns) as f32
    } else {
        0.0
    };
    // A ribbon's one frame is not stepped here (`UpdateParticles` 0x00584C20 has no flipbook step): its fill moves it
    // (`fill::quads`, 0x005851BF-0x0058540E).
    let mut landed: Vec<Vec3> = Vec::new();
    // A sprite's spin, angle and facing after its step (`UpdateOrientation` 0x0057C7B0, from the sprite updates
    // 0x005528E0, 0x005523E0, 0x00584C20 and 0x00584FC0). A mesh particle's spin is its own
    // (UpdateSpinAndMovementSpread 0x005ACCE0), and it has no facing.
    let spin_acceleration = live.spin_acceleration;
    let orient = |p: &mut Particle| {
        if sprite {
            sprite_particle_update_orientation(
                emitter.orientation_behavior,
                spin_acceleration,
                h,
                eye,
                p.position,
                p.velocity,
                &mut p.spin,
                &mut p.angle,
                &mut p.axes,
            );
        } else {
            // A physics particle's: its spin without a spread (UpdateSpinAndMovementSpread 0x005ACCE0).
            let mut velocity = p.velocity;
            mesh_particle_update_spin_and_movement_spread(
                &mut velocity,
                &mut p.spin,
                &mut p.angle,
                eye.forward,
                [0.0, 0.0],
                0.0,
                spin_acceleration,
                h,
                &mut || 0,
            );
        }
    };
    let mut moving = |p: &mut Particle, random: &mut Lcg| {
        // A physics particle is a PhysX sphere of its own (the emitter's Update 0x005534C0; CreatePhysicsActor 0x00554080, from
        // 0x005525B0): each frame the
        // emitter's world axis acceleration is added as an acceleration (0x00554220: the wrapper's slot +0x20, `PhysicsParticleActor::AddForce` 0x00819E30, which
        // hands the vector and the mode, 5, to the actor's world `addForce`, slot +0x120 at 0x00819E82; the gravity
        // value is a switch: below), and its place taken from the pose; radius max(scale A, B)
        // times the object's scale, once (0x00551908). Its material is the emitter's (0x00550370): at a touch the velocity's
        // normal part is reversed by the restitution and its tangent part lessened by the friction, as a swept sphere
        // (`Ground::particle_sweep`, over the level's statics alone: group 5, never a creature, placeable or
        // particle, DAOLib COLLISION.md section 7) takes them, which is inferred: this scene does not simulate. One that can splat
        // (group 6, the one group that reports a contact) lands there, 0.01 off the surface (0x00554280), and goes
        // (0x0055248A); the rest bounce until they age out.
        // The orientation updates after it (UpdateFromPhysics, then UpdateOrientation 0x0057C7B0, from 0x005523E0): the
        // spin and angle step for it too (`orient`).
        if let Some(material) = register_physics(emitter.is_physics_emitter, emitter.bounciness, emitter.friction) {
            'body: {
                // The blueprint's gravity value (+0x358) is only a switch: the actor's creation (the call after 0x005541A9) tests it
                // against 0 and, at 0 or less, raises body flag 1 (NX_BF_DISABLE_GRAVITY, actor slot 0x164 at 0x005541A9's
                // argument; PhysX 5's `PxActorFlag::eDISABLE_GRAVITY` set on the actor); otherwise the actor falls under
                // the scene's gravity, whatever the value.
                let gravity = if live.gravity <= 0.0 { 0.0 } else { 1.0 };
                // `UpdateFromPhysics` (0x00554220) adds the params' +0xA0 (the node's +0x3D0, the params at +0x330 from
                // 0x005524D2) in mode 5 (`PUSH 0x5` at 0x00554243, NX_ACCELERATION): the world acceleration as the physics
                // emitter's update turned it by the object's orientation where it is object-space (0x00553844-0x0055388E).
                let world = acceleration + Vec3::new(0.0, 0.0, -PARTICLE_GRAVITY * gravity);
                let v = p.body + world * h;
                let to = p.position + v * h;
                let radius = set_actor_radius(&emitter.age_map, &live, p, scale);
                // 0.1 at its creation (0x00554080), its fill's after.
                let radius = if p.age <= h { 0.1 } else { radius.max(1e-3) };
                if emitter.can_particles_splat && ground.is_some_and(|g| g.particle_touches(p.position, radius)) {
                    // Touching where it starts: its normal up (as `Ground::particle_sweep` takes a touch at the start).
                    landed.push(landing(p.position, Vec3::Z, radius));
                    p.age = -1.0;
                    break 'body;
                }
                let touch = ground.and_then(|g| g.particle_sweep(p.position, to, radius));
                let Some((centre, n)) = touch else {
                    p.position = to;
                    p.body = v;
                    break 'body;
                };
                if emitter.can_particles_splat {
                    landed.push(landing(centre, n, radius));
                    p.age = -1.0;
                    break 'body;
                }
                let along = v.dot(n);
                let tangent = v - n * along;
                p.position = centre;
                // The material's static friction has no part in this swept response.
                p.body = tangent * (1.0 - material.dynamic_friction).clamp(0.0, 1.0) - n * along * material.restitution;
            }
            orient(p);
            return;
        }
        if !sprite {
            // A mesh particle's motion, fall, pull toward the target and hit (MeshParticle::Update 0x005AC5E0, after its
            // carry above).
            let mut position = p.position;
            let mut velocity = p.velocity;
            mesh_particle_update(
                &mut position,
                &mut velocity,
                &mut p.age,
                live.acceleration,
                acceleration,
                live.gravity,
                target.map(|t| MeshParticleTarget {
                    position: t,
                    attraction: live.attraction,
                    radius: live.radius,
                    kill_when_hit: emitter.kill_particle_when_target_hit,
                }),
                h,
            );
            p.position = position;
            // The velocity turned now and then by the movement spread, only with a spread in x or y
            // (UpdateSpinAndMovementSpread 0x005ACCF4-0x005ACD06), about the camera's forward x v and v x that
            // (ApplyMovementSpread 0x005ACB00); the spin and angle step after it, in the same call.
            mesh_particle_update_spin_and_movement_spread(
                &mut velocity,
                &mut p.spin,
                &mut p.angle,
                eye.forward,
                live.movement_spread,
                live.movement_delay,
                spin_acceleration,
                h,
                &mut || random.raw(),
            );
            p.velocity = velocity;
            return;
        }
        // SpriteParticle::Update (0x0057BF30): acceleration along the velocity and the world axis' into the velocity,
        // gravity never entering it, then the pull toward the emitter's target (DAOLib dev/EFFECTS.md "An emitter's
        // target", bf55a81): the position moved, the velocity untouched; radius -1 reaches everywhere, 0 (the file's
        // default) nowhere, else a linear falloff to its edge; a negative attraction repels. With
        // KillParticleWhenTargetHit a hit ages the particle -1, and it goes at the next pass.
        sprite_particle_update(
            &mut p.position,
            &mut p.velocity,
            &mut p.age,
            live.acceleration,
            acceleration,
            live.gravity,
            target.map(|t| MeshParticleTarget {
                position: t,
                attraction: live.attraction,
                radius: live.radius,
                kill_when_hit: emitter.kill_particle_when_target_hit,
            }),
            h,
        );
        // The velocity turned now and then by the movement spread (0x0057C340): a sprite's is UpdateOrientation's first
        // work, before the spin, and only with a spread in x or y (0x0057C7CC-0x0057C7E8), about the particle's axes as
        // its last orientation left them (+0x40, +0x50, +0x60): A then B; for a facing along its velocity or the world's
        // Z, its normal then B; for any other, zero axes (0x0057C3C4).
        let [spread_x, spread_y] = live.movement_spread;
        let spreads = spread_x != 0.0 || spread_y != 0.0;
        if spreads {
            let Axes { a, b, normal } = p.axes;
            let (first, second) = match SPREAD_FIRST_AXIS.get(emitter.orientation_behavior as usize) {
                Some(SpreadAxis::A) => (a, b),
                Some(SpreadAxis::Facing) => (normal, b),
                None => (Vec3::ZERO, Vec3::ZERO),
            };
            p.velocity = apply_movement_spread(
                p.velocity,
                first,
                second,
                live.movement_delay,
                live.movement_spread,
                h,
                random,
            );
        }
        orient(p);
    };
    // The splats age before the particles move (UpdateSplats 0x005411B0, the first call of 0x005523E0 and 0x005528E0): one
    // a particle leaves this step is not aged in it.
    let splat = emitter.splat.as_ref().filter(|s| s.width > 0.0);
    if let Some(splat) = splat {
        update_splats(&mut sim.splats, splat, h);
    }
    let dies = |p: &Particle| p.age < 0.0 || (p.inv_life >= 0.0 && p.age * p.inv_life >= 1.0);
    if linked {
        // In birth order; a death takes every older particle with it (popped from the head).
        let mut dead = None;
        for (i, p) in sim.particles.iter_mut().enumerate() {
            if p.age >= 0.0 {
                p.age += h;
            }
            if dies(p) {
                dead = Some(i);
            }
        }
        if let Some(i) = dead {
            sim.particles.drain(..=i);
        }
        for p in &mut sim.particles {
            moving(p, random);
        }
    } else {
        let mut limit = updated
            .as_deref()
            .map_or(sim.particles.len(), |&n| n.min(sim.particles.len()));
        let mut i = 0;
        while i < limit {
            let p = &mut sim.particles[i];
            if p.age >= 0.0 {
                p.age += h;
            }
            if dies(p) {
                // The last particle takes a dead one's slot (0x005529A0; the physics emitter's own, RemoveParticleSwapLast
                // 0x005521E0, which also frees its actor: none here), and the count to update drops (0x005843CC).
                sim.particles.swap_remove(i);
                limit -= 1;
                continue;
            }
            p.frame += particle_fps_step;
            moving(p, random);
            i += 1;
        }
        if let Some(updated) = updated {
            *updated = limit;
        }
    }

    // Those landed become splats (0x00552491, SpawnSplat 0x005405E0); a splat spawned gives the emitter its box
    // (0x0054105A-0x005410F1).
    if let Some(splat) = splat {
        for at in landed {
            let spawned = sim.splats.len();
            spawn_splat(&mut sim.splats, splat, at, ground, random);
            if let Some(record) = sim.splats.get(spawned) {
                sim.bounds.splat_spawned(record.vertices.iter().map(|&(p, _)| p));
            }
        }
    }
    // The emit bit (0x005530DC-0x005530EF, 0x005538BD-0x00553C69): clear, neither the spawn count nor the spawns, so a
    // burst stays armed, nor the fill: what is alive goes on ageing unseen (`simulate_emitters` hides it).
    if !emit {
        return;
    }
    // The spawn count (0x0053EC80).
    let from = previous.matrix.translation();
    let to = now.matrix.translation();
    // A negative count spawns none here. The exe's loops read it unsigned (`TEST; JBE` and `JC`: the sprite's at
    // 0x00553472, the physics emitter's at 0x00553B15 and 0x00553C44), so about 2^32 spawns, each drawing its place and
    // refused once full; only a negative birth rate in the data gives one.
    let count = compute_spawn_count(
        &SpawnRates {
            kind: emitter.kind,
            per_metre: emitter.birth_rate_per_meter,
            birth_rate: live.birth_rate,
            birth_rate_range: live.birth_rate_range,
        },
        &mut sim.carry,
        &mut sim.armed,
        to - from,
        h,
        random,
    )
    .max(0) as usize;
    // Born on the owner's shapes (0x005420F0): the births, unchanged in number, split over the shapes by volume, each
    // shape's share carried between steps. A spawn volume wins; without shapes the emitter emits where it is.
    let attach = emitter
        .attachment
        .filter(|_| emitter.spawn_volume.is_none() && !sim.shapes.is_empty());
    let sources: Vec<Option<usize>> = match attach {
        Some(_) => {
            let total: f32 = sim.shapes.iter().map(|s| s.volume).sum();
            let mut sources = Vec::new();
            for (i, shape) in sim.shapes.iter().enumerate() {
                // A carry of exactly 1 waits for the next step (Update 0x00552CF0, 0x00553253).
                let (carry, whole) =
                    crate::rendering::emitter_update::shape_share(sim.shares[i], count as u32, shape.volume, total);
                sim.shares[i] = carry;
                sources.extend(std::iter::repeat_n(Some(i), whole as usize));
            }
            sources
        }
        None => vec![None; count],
    };
    let count = sources.len();
    for (i, source) in sources.into_iter().enumerate() {
        // The place is the update's, made before the spawn's own full test (slot 0x98 at 0x0055346D and 0x005532EF; the
        // test is `SpawnParticle`'s, 0x00552AFE), so a spawn dropped full has taken its draws all the same.
        // A linked emitter born by the metre lays its joints evenly along its move, the last on its place, the move times
        // i + 1 over the count (0x00553358-0x005533C6); any other is born at a random point of the move, a draw over 32767
        // (0x005533DA-0x00553432, the double at 0x00AF7EB0). One born on a shape draws no point of the move (0x005531A0).
        let at = if source.is_some() {
            to
        } else if linked && emitter.birth_rate_per_meter {
            from + (to - from) * ((i + 1) as f32 / count as f32)
        } else {
            from + (to - from) * random.u()
        };
        let placed = source.zip(attach).map(|(at, a)| {
            let (p, n) = sample_shape(&sim.shapes[at], a.surface, random);
            // The node's turned unit z (`Quaternion::GetZAxis` 0x004CBD80 of its orientation).
            let along_z = now.orientation.z_axis();
            (p, if a.use_normal { n } else { along_z })
        });
        if linked {
            // The UV counter moves on before the full test: a dropped spawn still counts.
            if let Some(r) = sim.ribbon.as_mut()
                && emitter.uv_distribution_size > 0
            {
                r.uv_count = (r.uv_count + 1).rem_euclid(i64::from(emitter.uv_distribution_size));
            }
            if sim.particles.len() >= MOST_LINKED {
                continue;
            }
        } else if sim.particles.len() >= MOST_PARTICLES {
            continue;
        }
        // InheritVelocityInsteadOfPos: the node's move (+0x470 less +0x480) over the float at the graphics singleton's
        // +0x3C (0x00C31650, read at 0x0053FCC1-0x0053FCC7), for which the step `h` is passed (0x0053FCB8-0x0053FD11; the
        // post-load clears the flag with no inheritance, 0x00561EA4). `Vector3::DivideScalar` (0x004D47E0) multiplies by
        // the divisor's reciprocal rounded to a float.
        let inherited = if emitter.inherit_velocity_instead_of_pos && emitter.particle_inheritance != 0 {
            (frame.position - previous_frame.position).divide_scalar(h)
        } else {
            Vec3::ZERO
        };
        let mut p = birth(
            emitter,
            &live,
            at,
            placed,
            now,
            x_axis,
            y_axis,
            linked,
            target.filter(|_| emitter.spawn_direction_tracks_target),
            inherited,
            eye,
            random,
        );
        // A mesh particle's roll axis, turned by the emitter's rotation at its birth (`InitRoll` 0x005AC9A0).
        if mesh {
            p.axes.a = now.orientation.rotate(Vec3::from_array(emitter.mesh_roll_axis));
        }
        sim.particles.push(p);
    }
}

/// Where a physics particle of radius `radius` touching with its centre at `centre` lands (OnContact 0x00554280): its
/// touch, the centre less the radius along the touch's `outward` normal, put off along the contact's reversed normal.
/// The exe passes OnContact a contact record's point (+0x08) and normal (+0x14, 0x0046E1E4-0x0046E1EE) from its physics
/// scene's contact list (slot +0x84 at 0x0046E082), which this scene, simulating nothing, has not: the sweep's touch
/// (`Ground::particle_sweep`) stands for the record here, its point on the surface and its normal the touch's own
/// reversed, so the particle lands 0.01 clear of the surface.
pub fn landing(centre: Vec3, outward: Vec3, radius: f32) -> Vec3 {
    let contact = centre - outward * radius;
    on_contact(contact, -outward)
}

/// The axis a movement spread turns about first, then B (+0x50).
enum SpreadAxis {
    /// The particle's A (+0x40, 0x0057C3CD).
    A,
    /// The particle's facing (+0x60, 0x0057C3D3).
    Facing,
}

/// ApplyMovementSpread's (0x0057C340) switch on the facing: its table at 0x0057C4D0, one entry for each facing the
/// `CMP EAX, 0x4; JA` at 0x0057C3A9 lets in, the first three to 0x0057C3CD, the last two to 0x0057C3D3. Past the table
/// both axes stay zero.
const SPREAD_FIRST_AXIS: &[SpreadAxis] = &[
    SpreadAxis::A,
    SpreadAxis::A,
    SpreadAxis::A,
    SpreadAxis::Facing,
    SpreadAxis::Facing,
];

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::math::{Quat, Vec2, Vec3};
    #[allow(unused_imports)]
    use crate::rendering::emitter::blueprint::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::sim::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::test_frames::*;

    /// FillQuadsStandardVertex 0x00551450, SetActorRadius at 0x00551908: the sphere's radius is the larger half-extent
    /// with the object's scale once, though the quad's corners take it twice.
    #[test]
    fn fill_quads_standard_vertex_gives_the_sphere_the_larger_half_extent() {
        let emitter = Emitter {
            is_physics_emitter: true,
            age_map_scale_x_multiplier: 1.0,
            age_map_scale_y_multiplier: 1.0,
            age_map: vec![AgeKey {
                life_elapsed: 0.0,
                scale_x: 2.0,
                scale_y: 3.0,
                colour: [1.0; 4],
            }],
            ..Emitter::default()
        };
        let live = Live::of(&emitter);
        let p = Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age: 0.5,
            inv_life: 1.0,
            size: 0.5,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: crate::rendering::particle_orientation::WORLD_AXES,
        };
        // max(2, 3) x 0.5 x 2: the scale once, not 3 x 0.5 x 4.
        assert_eq!(set_actor_radius(&emitter.age_map, &live, &p, 2.0), 3.0);
    }

    /// FillQuadsTangentVertex 0x00551990, SetActorRadius at 0x00551EFE: the sphere's radius is the larger of the age map's
    /// two scales with the live multipliers, the object's scale not taken (0x00551E98-0x00551EB0).
    #[test]
    fn fill_quads_tangent_vertex_gives_the_sphere_the_larger_scale_without_the_objects() {
        let emitter = Emitter {
            is_physics_emitter: true,
            age_map_scale_x_multiplier: 3.0,
            age_map_scale_y_multiplier: 1.0,
            age_map: vec![AgeKey {
                life_elapsed: 0.0,
                scale_x: 2.0,
                scale_y: 4.0,
                colour: [1.0; 4],
            }],
            ..Emitter::default()
        };
        let live = Live::of(&emitter);
        let p = Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age: 0.5,
            inv_life: 1.0,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: crate::rendering::particle_orientation::WORLD_AXES,
        };
        // max(2 x 3, 4 x 1), the object's scale of 5 not taken.
        assert_eq!(actor_radius_scale(true, 5.0), 1.0);
        assert_eq!(
            set_actor_radius(&emitter.age_map, &live, &p, actor_radius_scale(true, 5.0)),
            6.0
        );
        // The standard fill's takes it once (0x00551908).
        assert_eq!(actor_radius_scale(false, 5.0), 5.0);
    }

    /// Fixture: a camera at the origin looking along -y, z up.
    const EYE: Eye = Eye {
        at: Vec3::new(0.0, 0.0, 0.0),
        forward: Vec3::new(0.0, -1.0, 0.0),
        up: Vec3::new(0.0, 0.0, 1.0),
        right: Vec3::new(1.0, 0.0, 0.0),
    };

    #[test]
    fn a_ribbons_death_takes_every_older_joint() {
        let emitter = Emitter {
            link_particles_together: true,
            life: 1.0,
            ..Emitter::default()
        };
        let joint = |age: f32, inv_life: f32| Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age,
            inv_life,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: Axes::default(),
        };
        let mut sim = EmitterSim::bare(&emitter);
        // The middle one dies (0.6 of a 0.5 s life); the oldest, alive, goes with it.
        sim.particles = vec![joint(0.5, 1.0), joint(0.5, 2.0), joint(0.2, 1.0)];
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        assert_eq!(sim.particles.len(), 1);
        assert!((sim.particles[0].age - 0.3).abs() < 1e-6);
    }

    /// One step of a ribbon at rest, its emit bit clear unless `emit`.
    fn ribbon_step(
        sim: &mut EmitterSim,
        emitter: &Emitter,
        emit: bool,
        from: NodeFrame,
        to: NodeFrame,
        random: &mut Lcg,
    ) {
        step_emitter(
            sim,
            emitter,
            0.1,
            from,
            to,
            from.pose(),
            to.pose(),
            Quat::IDENTITY,
            None,
            emit,
            None,
            1.0,
            random,
            &EYE,
        );
    }

    fn linked(random_start: bool) -> Emitter {
        Emitter {
            link_particles_together: true,
            flipbook_random_start_frame: random_start,
            life: 100.0,
            ..Emitter::default()
        }
    }

    /// ObjectNodeEmitterSpriteLinked 0x00586090, 0x00586109: a new ribbon's UV counter (+0x528) is -1, so its first
    /// joint takes UV row 0 (the counter moves on before the birth).
    #[test]
    fn object_node_emitter_sprite_linked_starts_its_uv_counter_at_minus_one() {
        let emitter = linked(false);
        let a = Default::default();
        let mut sim = EmitterSim::bare(&emitter);
        ribbon_step(&mut sim, &emitter, false, a, a, &mut Lcg::default());
        assert_eq!(sim.ribbon.unwrap().uv_count, -1);

        let emitter = Emitter {
            birth_rate_per_meter: true,
            birth_rate: 1.0,
            uv_distribution_size: 4,
            ..linked(false)
        };
        let mut sim = EmitterSim::bare(&emitter);
        let to = from_translation(Vec3::new(1.0, 0.0, 0.0));
        ribbon_step(&mut sim, &emitter, true, a, to, &mut Lcg::default());
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.ribbon.unwrap().uv_count, 0);
    }

    /// ObjectNodeEmitterSpriteLinked 0x00586090, 0x0058612B and 0x00586161: with the blueprint's random start frame
    /// (+0x203) clear, the ribbon's frame (+0x52C) is 0 and nothing is drawn.
    #[test]
    fn object_node_emitter_sprite_linked_starts_at_frame_zero_without_a_random_start() {
        let emitter = linked(false);
        let a = Default::default();
        let mut sim = EmitterSim::bare(&emitter);
        let mut random = Lcg::default();
        ribbon_step(&mut sim, &emitter, false, a, a, &mut random);
        assert_eq!(sim.ribbon.unwrap().frame, 0.0);
        assert_eq!(random.0, Lcg::default().0);
    }

    /// ObjectNodeEmitterSpriteLinked 0x00586090, 0x00586134-0x0058616B: with a random start frame the ribbon's frame is
    /// one draw, s = s x 0x343FD + 0x269EC3, (s >> 16) & 0x7FFF, times 1 / 32767 (the double at 0x00AF7EB0).
    #[test]
    fn object_node_emitter_sprite_linked_draws_its_start_frame_over_32767() {
        let emitter = linked(true);
        let a = Default::default();
        let mut sim = EmitterSim::bare(&emitter);
        let mut random = Lcg(7);
        ribbon_step(&mut sim, &emitter, false, a, a, &mut random);
        let s = 7u32.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        assert_eq!(random.0, s);
        let drawn = ((s >> 16) & 0x7FFF) as f32 / 32767.0;
        assert_eq!(sim.ribbon.unwrap().frame, drawn);
        assert!((0.0..=1.0).contains(&drawn));
    }

    /// ObjectNodeEmitterSpriteLinked 0x00586090: the start frame is drawn once, when the ribbon is made; later steps draw
    /// none for it and keep it (with no flipbook type the frame does not move).
    #[test]
    fn object_node_emitter_sprite_linked_draws_its_start_frame_once() {
        let emitter = linked(true);
        let a = Default::default();
        let mut sim = EmitterSim::bare(&emitter);
        let mut random = Lcg(7);
        ribbon_step(&mut sim, &emitter, false, a, a, &mut random);
        let frame = sim.ribbon.unwrap().frame;
        let after_one = random.0;
        ribbon_step(&mut sim, &emitter, false, a, a, &mut random);
        ribbon_step(&mut sim, &emitter, false, a, a, &mut random);
        assert_eq!(sim.ribbon.unwrap().frame, frame);
        assert_eq!(random.0, after_one);
    }

    /// `UpdateParticles` 0x00584C20 has no flipbook step: a ribbon's frame (+0x52C) is moved by its fill (0x005853F8)
    /// alone, so a step, with a flipbook type, leaves it.
    #[test]
    fn a_ribbons_step_leaves_its_frame_to_the_fill() {
        let emitter = Emitter {
            flipbook_type: 1,
            flipbook_frames_per_second: 8.0,
            flipbook_rows: 2,
            flipbook_columns: 2,
            ..linked(false)
        };
        let a = Default::default();
        let mut sim = EmitterSim::bare(&emitter);
        let mut random = Lcg::default();
        ribbon_step(&mut sim, &emitter, false, a, a, &mut random);
        ribbon_step(&mut sim, &emitter, false, a, a, &mut random);
        assert_eq!(sim.ribbon.unwrap().frame, 0.0);
    }

    /// ObjectNodeEmitterSpriteLinked 0x00586090, 0x005860F5 and 0x005860FF: a new ribbon's ring is empty (head and
    /// count 0): it holds no joints until it births.
    #[test]
    fn object_node_emitter_sprite_linked_starts_with_no_joints() {
        let emitter = linked(true);
        let a = Default::default();
        let mut sim = EmitterSim::bare(&emitter);
        ribbon_step(&mut sim, &emitter, false, a, a, &mut Lcg::default());
        assert!(sim.ribbon.is_some());
        assert!(sim.particles.is_empty());
    }

    #[test]
    fn a_target_pulls_with_a_falloff_and_a_hit_kills() {
        let emitter = Emitter {
            life: 10.0,
            target_attraction: 2.0,
            target_radius: 4.0,
            kill_particle_when_target_hit: true,
            ..Emitter::default()
        };
        let particle = |x: f32, vx: f32| Particle {
            position: Vec3::new(x, 0.0, 0.0),
            velocity: Vec3::new(vx, 0.0, 0.0),
            body: Vec3::new(vx, 0.0, 0.0),
            age: 0.0,
            inv_life: 0.1,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: Axes::default(),
        };
        let mut sim = EmitterSim::bare(&emitter);
        // 2 m from the target: pulled at 2 x (1 - 2/4) = 1 m/s; 5 m off: out of reach; 0.05 m off and moving
        // at 1 m/s toward it: a hit within the step.
        sim.particles = vec![particle(2.0, 0.0), particle(5.0, 0.0), particle(0.05, -1.0)];
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            Some(Vec3::ZERO),
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        let xs: Vec<f32> = sim.particles.iter().map(|p| p.position.x).collect();
        assert!((xs[0] - 1.9).abs() < 1e-4, "{xs:?}");
        assert!((xs[1] - 5.0).abs() < 1e-4, "{xs:?}");
        assert!(sim.particles[2].age < 0.0, "the hit one is aged -1");
    }

    fn resting(age: f32) -> Particle {
        Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age,
            inv_life: 0.01,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: crate::rendering::particle_orientation::WORLD_AXES,
        }
    }

    /// Update 0x00552CF0, 0x00552E02-0x00552E3B: an update is one step of the delta it is given, which ages each particle
    /// by that delta once.
    #[test]
    fn an_update_is_one_step_of_its_delta() {
        let emitter = Emitter {
            life: 100.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles.push(resting(0.5));
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.25,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        assert_eq!(sim.particles[0].age, 0.75);
    }

    /// Update 0x00552CF0: the particles' update (slot 0xA0, 0x005530DA) comes before the step's births, so one born in a
    /// step has not aged in it.
    #[test]
    fn the_particles_age_before_the_steps_births() {
        let emitter = Emitter {
            birth_rate: 10.0,
            life: 100.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles.push(resting(0.0));
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        assert_eq!(sim.particles.len(), 2);
        assert!((sim.particles[0].age - 0.1).abs() < 1e-6);
        assert_eq!(sim.particles[1].age, 0.0);
    }

    /// Update 0x00552CF0, 0x005530EF-0x005530F1: with the emit bit clear the particles still update, but there is no spawn
    /// count and no birth.
    #[test]
    fn a_cleared_emit_bit_ages_the_particles_and_births_none() {
        let emitter = Emitter {
            birth_rate: 10.0,
            life: 100.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles.push(resting(0.0));
        // A spawn count taken would add the step to this carry and drop it at the birth.
        sim.carry = 0.05;
        let mut random = Lcg::default();
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.particles.len(), 1);
        assert!((sim.particles[0].age - 0.1).abs() < 1e-6);
        assert_eq!(sim.carry, 0.05);
        assert_eq!(random.0, Lcg::default().0);
    }

    /// Update 0x00552CF0, 0x00553358-0x005533C6: a linked emitter born by the metre lays birth i of n at the move times
    /// (i + 1) / n, the last on its place.
    #[test]
    fn a_linked_emitter_by_the_metre_lays_its_joints_evenly_ending_on_its_place() {
        let emitter = Emitter {
            link_particles_together: true,
            birth_rate_per_meter: true,
            birth_rate: 1.0,
            life: 100.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        let from = Default::default();
        let to = from_translation(Vec3::new(4.0, 0.0, 0.0));
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            from,
            to,
            from.pose(),
            to.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        let xs: Vec<f32> = sim.particles.iter().map(|p| p.position.x).collect();
        assert_eq!(xs, [1.0, 2.0, 3.0, 4.0]);
    }

    /// Update 0x00552CF0, 0x005533DA-0x00553432: any other emitter born on its move is born at the move times a draw of
    /// the shared generator over 32767 (the double at 0x00AF7EB0), the first of the step's draws here.
    #[test]
    fn an_emitter_is_born_at_a_draw_over_32767_of_its_move() {
        let emitter = Emitter {
            birth_rate: 10.0,
            life: 100.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        let from = Default::default();
        let to = from_translation(Vec3::new(1000.0, 0.0, 0.0));
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            from,
            to,
            a,
            a,
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        // The first draw of a state of 1: (1 * 0x343FD + 0x269EC3) >> 16 & 0x7FFF = 41.
        let mut first = Lcg::default();
        assert_eq!(first.raw(), 41);
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].position.x, 1000.0 * (41.0 / 32767.0));
    }

    fn on_shapes(volumes: &[f32]) -> (Emitter, EmitterSim) {
        let emitter = Emitter {
            birth_rate: 40.0,
            life: 100.0,
            attachment: Some(Attachment {
                kind: 1,
                surface: false,
                use_normal: false,
            }),
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.shapes = volumes
            .iter()
            .map(|&volume| WorldShape {
                kind: ShapeKind::Sphere,
                a: Vec3::new(5.0, 5.0, 5.0),
                b: Vec3::new(5.0, 5.0, 5.0),
                radius: 0.0,
                half: Vec3::ZERO,
                axes: [Vec3::X, Vec3::Y, Vec3::Z],
                volume,
            })
            .collect();
        sim.shares = vec![0.0; volumes.len()];
        (emitter, sim)
    }

    /// Update 0x00552CF0, 0x00553212-0x00553284: four births a step over shapes of volume 1 and 3 give the first a carry of
    /// exactly 1, which waits (0x00553253), and the second 3 births; the next step the first's carry of 2 gives 2.
    #[test]
    fn a_shapes_carry_of_exactly_one_waits_a_step() {
        let (emitter, mut sim) = on_shapes(&[1.0, 3.0]);
        let mut random = Lcg::default();
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.particles.len(), 3);
        assert_eq!(sim.shares, [1.0, 0.0]);
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.particles.len(), 8);
        assert_eq!(sim.shares, [0.0, 0.0]);
    }

    /// Update 0x00552CF0, 0x00553290-0x005532EF: a birth on a bound shape is placed by the shape's sampler (here a point
    /// sphere, so its centre) and takes no draw for a point of the move: the step draws only the sampler's one and the
    /// birth's five (speed, life, size, spin and angle).
    #[test]
    fn a_birth_on_a_shape_is_placed_by_it_and_draws_no_point_of_the_move() {
        let (emitter, mut sim) = on_shapes(&[1.0]);
        let mut random = Lcg::default();
        let from = Default::default();
        let to = from_translation(Vec3::new(1000.0, 0.0, 0.0));
        let a = Default::default();
        // 4 births of volume 1 over 1: a carry of 4, all born.
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            from,
            to,
            a,
            a,
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.particles.len(), 4);
        assert!(sim.particles.iter().all(|p| p.position == Vec3::new(5.0, 5.0, 5.0)));
        let mut expected = Lcg::default();
        for _ in 0..4 * 6 {
            expected.raw();
        }
        assert_eq!(random.0, expected.0);
    }

    /// Update 0x00552CF0, 0x00553074-0x005530BE: an object-space world axis acceleration is turned by the object's
    /// orientation (`Object::GetOrientation` 0x0054F720, `Quaternion::RotateVector` 0x004CB6D0), not by the node's matrix
    /// and its scale.
    #[test]
    fn an_object_space_acceleration_is_turned_by_the_objects_orientation() {
        let emitter = Emitter {
            object_space_acceleration: true,
            world_axis_acceleration: [1.0, 0.0, 0.0],
            life: 100.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles.push(resting(0.0));
        let scaled = from_scale(Vec3::new(2.0, 2.0, 2.0));
        let turned = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        step_emitter(
            &mut sim,
            &emitter,
            0.5,
            scaled,
            scaled,
            scaled.pose(),
            scaled.pose(),
            turned,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        let v = sim.particles[0].velocity;
        assert!((v - Vec3::new(0.0, 0.5, 0.0)).length() < 1e-5, "{v:?}");
    }

    /// Update 0x00552CF0: the place along the move is drawn (0x005533DA) before the spawn's own full test (`SpawnParticle`
    /// 0x00552AF0, 0x100 at 0x00552AFE), and the loop runs the whole count (0x00553474), so a full emitter's five dropped
    /// births still take one draw each.
    #[test]
    fn a_birth_dropped_full_has_drawn_its_place() {
        let emitter = Emitter {
            birth_rate: 10.0,
            life: 100.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![resting(0.0); MOST_PARTICLES];
        let mut random = Lcg::default();
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.5,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.particles.len(), MOST_PARTICLES);
        let mut expected = Lcg::default();
        for _ in 0..5 {
            expected.raw();
        }
        assert_eq!(random.0, expected.0);
    }

    /// A mesh emitter (a mesh particle model, not physics) living long.
    fn mesh(emitter: Emitter) -> Emitter {
        Emitter {
            mesh_particle_model: "chunk.mmh".to_owned(),
            life: 100.0,
            ..emitter
        }
    }

    fn mesh_step(sim: &mut EmitterSim, emitter: &Emitter, h: f32, from: NodeFrame, to: NodeFrame, random: &mut Lcg) {
        let a = Default::default();
        step_emitter(
            sim,
            emitter,
            h,
            from,
            to,
            a,
            a,
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            random,
            &EYE,
        );
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584344-0x00584355: an age of 0 or more takes the step;
    /// a negative age does not, and dies (0x0058435B).
    #[test]
    fn object_node_emitter_mesh_update_ages_only_an_age_of_zero_or_more() {
        let emitter = mesh(Emitter::default());
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![resting(0.0), resting(-1.0)];
        let a = Default::default();
        mesh_step(&mut sim, &emitter, 0.25, a, a, &mut Lcg::default());
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].age, 0.25);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584358-0x005843D1: a particle dies at age times inverse
    /// life of 1 or more; the last takes its slot and, the index stepped back (0x005843C9), is updated in the same pass.
    #[test]
    fn object_node_emitter_mesh_update_kills_by_swapping_in_the_last() {
        let emitter = mesh(Emitter::default());
        let mut sim = EmitterSim::bare(&emitter);
        let mut dying = resting(0.95);
        dying.inv_life = 1.0;
        let mut kept = resting(0.2);
        kept.size = 2.0;
        sim.particles = vec![dying, resting(0.1), kept];
        let a = Default::default();
        mesh_step(&mut sim, &emitter, 0.1, a, a, &mut Lcg::default());
        assert_eq!(sim.particles.len(), 2);
        assert_eq!(sim.particles[0].size, 2.0);
        assert!((sim.particles[0].age - 0.3).abs() < 1e-6);
        assert!((sim.particles[1].age - 0.2).abs() < 1e-6);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80: the update never writes +0x3D0, which `MeshParticle::Update`
    /// reads as its world axis acceleration (params +0xA0, 0x005843DB), so it stays the constructor's 0 (0x0053E2C0):
    /// a mesh particle gains no velocity from the blueprint's, object space or not; a sprite's does.
    #[test]
    fn object_node_emitter_mesh_update_takes_no_world_axis_acceleration() {
        for object_space in [false, true] {
            let sprite = Emitter {
                world_axis_acceleration: [1.0, 0.0, 0.0],
                object_space_acceleration: object_space,
                life: 100.0,
                ..Emitter::default()
            };
            let meshed = mesh(sprite.clone());
            let a = Default::default();
            let mut sim = EmitterSim::bare(&meshed);
            sim.particles.push(resting(0.0));
            mesh_step(&mut sim, &meshed, 0.5, a, a, &mut Lcg::default());
            assert_eq!(sim.particles[0].velocity, Vec3::ZERO);
            let mut sim = EmitterSim::bare(&sprite);
            sim.particles.push(resting(0.0));
            mesh_step(&mut sim, &sprite, 0.5, a, a, &mut Lcg::default());
            assert!((sim.particles[0].velocity.x - 0.5).abs() < 1e-6);
        }
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x005842D6-0x00584317 and 0x0058440F: a mesh particle's
    /// frame moves by fps * step / (rows * columns) only with a flipbook type (+0x200); with none it stays.
    #[test]
    fn object_node_emitter_mesh_update_moves_the_frame_only_with_a_flipbook_type() {
        let framed = |flipbook_type: u32| {
            let emitter = mesh(Emitter {
                flipbook_type,
                flipbook_frames_per_second: 8.0,
                flipbook_rows: 2,
                flipbook_columns: 2,
                ..Emitter::default()
            });
            let mut sim = EmitterSim::bare(&emitter);
            sim.particles.push(resting(0.0));
            let a = Default::default();
            mesh_step(&mut sim, &emitter, 0.5, a, a, &mut Lcg::default());
            sim.particles[0].frame
        };
        assert_eq!(framed(0), 0.0);
        assert_eq!(framed(1), 1.0);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80: the particle loop (0x00584330-0x00584420) runs before the
    /// spawn count (0x00584451), so one born in the step has not aged in it.
    #[test]
    fn object_node_emitter_mesh_update_ages_before_it_births() {
        let emitter = mesh(Emitter {
            birth_rate: 10.0,
            ..Emitter::default()
        });
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles.push(resting(0.0));
        let a = Default::default();
        mesh_step(&mut sim, &emitter, 0.1, a, a, &mut Lcg::default());
        assert_eq!(sim.particles.len(), 2);
        assert!((sim.particles[0].age - 0.1).abs() < 1e-6);
        assert_eq!(sim.particles[1].age, 0.0);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584610-0x005846A8: unbound, each birth is at previous +
    /// draw / 32767 * (current - previous), the draw the step's first (the double at 0x00AF7EB0).
    #[test]
    fn object_node_emitter_mesh_update_births_at_a_draw_of_the_move() {
        let emitter = mesh(Emitter {
            birth_rate: 10.0,
            ..Emitter::default()
        });
        let mut sim = EmitterSim::bare(&emitter);
        let from = from_translation(Vec3::new(10.0, 0.0, 0.0));
        let to = from_translation(Vec3::new(1010.0, 0.0, 0.0));
        mesh_step(&mut sim, &emitter, 0.1, from, to, &mut Lcg::default());
        // The first draw of a state of 1: 41.
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].position.x, 10.0 + 1000.0 * (41.0 / 32767.0));
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x0058451C-0x0058457A: bound, each shape's share takes
    /// count * volume / total and births only above 1 (`FLD1; FCOMPP` at 0x00584545), so a share of exactly 1 waits.
    #[test]
    fn object_node_emitter_mesh_update_shares_births_by_volume_and_waits_at_one() {
        let (emitter, mut sim) = on_shapes(&[1.0, 3.0]);
        let emitter = mesh(emitter);
        let mut random = Lcg::default();
        let a = Default::default();
        mesh_step(&mut sim, &emitter, 0.1, a, a, &mut random);
        assert_eq!(sim.particles.len(), 3);
        assert_eq!(sim.shares, [1.0, 0.0]);
        mesh_step(&mut sim, &emitter, 0.1, a, a, &mut random);
        assert_eq!(sim.particles.len(), 8);
        assert_eq!(sim.shares, [0.0, 0.0]);
    }

    /// A particle at `age` with the inverse life `inv_life`, at rest at the origin.
    fn living(age: f32, inv_life: f32) -> Particle {
        Particle {
            inv_life,
            ..resting(age)
        }
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584358-0x00584373: after the step's ageing a particle
    /// dies once its age times its inverse life is 1 or more; below 1 (an inverse life of -1 always is) it lives.
    #[test]
    fn object_node_emitter_mesh_update_kills_at_the_whole_life() {
        let emitter = mesh(Emitter::default());
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![living(0.5, 1.0), living(0.5, -1.0), living(0.25, 1.0)];
        let a = Default::default();
        mesh_step(&mut sim, &emitter, 0.5, a, a, &mut Lcg::default());
        let mut lives: Vec<(f32, f32)> = sim.particles.iter().map(|p| (p.inv_life, p.age)).collect();
        lives.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(lives, [(-1.0, 1.0), (1.0, 0.75)]);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584375-0x005843CC: a dead particle's slot takes the
    /// array's last, which is updated there, and the count to update drops by one (0x005843CC), so the particle left
    /// beyond the count is not updated.
    #[test]
    fn object_node_emitter_mesh_update_drops_its_count_at_a_death() {
        let emitter = mesh(Emitter::default());
        let mut sim = EmitterSim::bare(&emitter);
        // Two to update of three: the first dies, the third (beyond the count) takes its slot.
        sim.particles = vec![living(0.95, 1.0), living(0.0, 0.01), living(0.0, 0.02)];
        let mut updated = 2;
        let a = Default::default();
        step_emitter_over(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            Some(&mut updated),
            &EYE,
        );
        assert_eq!(updated, 1);
        assert_eq!(sim.particles.len(), 2);
        assert_eq!(sim.particles[0].inv_life, 0.02);
        assert!((sim.particles[0].age - 0.1).abs() < 1e-6);
        assert_eq!(sim.particles[1].inv_life, 0.01);
        assert_eq!(sim.particles[1].age, 0.0);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584426-0x00584451: the spawn count takes the emitter's
    /// move this step (+0x450 less +0x460): one a metre over 4 m is 4 births.
    #[test]
    fn object_node_emitter_mesh_update_counts_its_births_from_its_move() {
        let emitter = mesh(Emitter {
            birth_rate_per_meter: true,
            birth_rate: 1.0,
            ..Emitter::default()
        });
        let mut sim = EmitterSim::bare(&emitter);
        let from = Default::default();
        let to = from_translation(Vec3::new(4.0, 0.0, 0.0));
        mesh_step(&mut sim, &emitter, 0.1, from, to, &mut Lcg::default());
        assert_eq!(sim.particles.len(), 4);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584610-0x005846A8: with no attachment a mesh emitter is
    /// born at a draw over 32767 of its move even linked and by the metre (the sprite's even spacing, 0x00553358, is not
    /// in it).
    #[test]
    fn object_node_emitter_mesh_update_births_at_a_draw_though_linked_by_the_metre() {
        let emitter = mesh(Emitter {
            link_particles_together: true,
            birth_rate_per_meter: true,
            birth_rate: 1.0,
            ..Emitter::default()
        });
        let mut sim = EmitterSim::bare(&emitter);
        let from = Default::default();
        let to = from_translation(Vec3::new(1.0, 0.0, 0.0));
        mesh_step(&mut sim, &emitter, 0.1, from, to, &mut Lcg::default());
        // The spawn count's signed draw, then the place's.
        let mut expected = Lcg::default();
        expected.signed();
        let u = expected.u();
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].position.x, u);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x00584583-0x005845DE: a birth on a bound shape is placed
    /// by the shape's sampler (here a point sphere, so its centre), not along the emitter's move.
    #[test]
    fn object_node_emitter_mesh_update_places_a_bound_birth_by_its_shape() {
        let (emitter, mut sim) = on_shapes(&[1.0]);
        let emitter = mesh(emitter);
        let from = Default::default();
        let to = from_translation(Vec3::new(1000.0, 0.0, 0.0));
        // 4 births of volume 1 over 1: a share of 4, all born.
        mesh_step(&mut sim, &emitter, 0.1, from, to, &mut Lcg::default());
        assert_eq!(sim.particles.len(), 4);
        assert!(sim.particles.iter().all(|p| p.position == Vec3::new(5.0, 5.0, 5.0)));
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x005844A3-0x005844A5: a spawn count of 0 jumps past the
    /// walk of the shape records (`TEST ESI, ESI; JBE 0x005846BD`), so no share is added to and each stays as it was.
    #[test]
    fn object_node_emitter_mesh_update_leaves_the_shares_at_a_count_of_zero() {
        let (emitter, mut sim) = on_shapes(&[1.0, 3.0]);
        let emitter = mesh(emitter);
        sim.live.birth_rate = 0.0;
        sim.shares = vec![0.5, 0.25];
        let a = Default::default();
        mesh_step(&mut sim, &emitter, 0.1, a, a, &mut Lcg::default());
        assert!(sim.particles.is_empty());
        assert_eq!(sim.shares, [0.5, 0.25]);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80, 0x0058447C: births go to the shape records only while
    /// +0x4C0 is set, which the binding sets only as it adds a record (`BindToPhysicsShapes` 0x005420F0, 0x005422A0), so
    /// an emitter bound to no shape is born on its move, the first at the draw of 41 over 32767.
    #[test]
    fn object_node_emitter_mesh_update_births_on_its_move_bound_to_no_shape() {
        let (emitter, mut sim) = on_shapes(&[]);
        let emitter = mesh(emitter);
        let from = Default::default();
        let to = from_translation(Vec3::new(1000.0, 0.0, 0.0));
        mesh_step(&mut sim, &emitter, 0.1, from, to, &mut Lcg::default());
        assert_eq!(sim.particles.len(), 4);
        assert_eq!(sim.particles[0].position.x, 1000.0 * (41.0 / 32767.0));
    }

    #[test]
    fn a_steady_emitter_drops_its_remainder() {
        // 7 a second at a 0.1 s step: one every two steps (0.2 s carries 1.4, the 0.4 dropped).
        let emitter = Emitter {
            birth_rate: 7.0,
            life: 1.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        let mut random = Lcg::default();
        let a = Default::default();
        let mut born = Vec::new();
        for _ in 0..10 {
            step_emitter(
                &mut sim,
                &emitter,
                0.1,
                a,
                a,
                a.pose(),
                a.pose(),
                Quat::IDENTITY,
                None,
                true,
                None,
                1.0,
                &mut random,
                &EYE,
            );
            born.push(sim.particles.len());
        }
        assert_eq!(born, [0, 1, 1, 2, 2, 3, 3, 4, 4, 5]);
    }

    #[test]
    fn a_burst_fires_once_when_armed() {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 3.0,
            life: 1.5,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        let mut random = Lcg::default();
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.05,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        step_emitter(
            &mut sim,
            &emitter,
            0.05,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.particles.len(), 3);
        assert!(!sim.armed);
    }

    #[test]
    fn gravity_moves_the_place_not_the_velocity() {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 1.0,
            life: 10.0,
            gravity_multiplier: 1.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        let mut random = Lcg::default();
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        for _ in 0..10 {
            step_emitter(
                &mut sim,
                &emitter,
                0.1,
                a,
                a,
                a.pose(),
                a.pose(),
                Quat::IDENTITY,
                None,
                true,
                None,
                1.0,
                &mut random,
                &EYE,
            );
        }
        let p = sim.particles[0];
        // One second fallen: 0.5 * 9.8 * 1^2.
        assert!((p.position.z + 4.9).abs() < 1e-3, "{}", p.position.z);
        assert_eq!(p.velocity, Vec3::ZERO);
    }

    /// Fixture: a blueprint's gravity value, the exe's own test being only whether the value is above 0.
    const GRAVITY_LOW: f32 = 0.5;
    /// Fixture: another, higher.
    const GRAVITY_HIGH: f32 = 3.0;
    /// Fixture: the steps a fall is run for.
    const STEPS: usize = 10;
    /// Fixture: each step's length, s.
    const STEP: f32 = 0.1;
    /// Fixture: how long a test particle lives, s.
    const LIFE: f32 = 10.0;

    /// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (the call after 0x005541A9 makes the actor): a physics
    /// particle's blueprint gravity above 0 leaves the scene's gravity to act whatever the value, and 0 or less disables it.
    #[test]
    fn create_physics_actor_takes_the_gravity_value_as_a_switch() {
        let fallen = |gravity_multiplier: f32| {
            let emitter = Emitter {
                kind: 1,
                birth_rate: 1.0,
                life: LIFE,
                is_physics_emitter: true,
                gravity_multiplier,
                ..Emitter::default()
            };
            let mut sim = EmitterSim::bare(&emitter);
            sim.armed = true;
            let mut random = Lcg::default();
            let a = Default::default();
            for _ in 0..=STEPS {
                step_emitter(
                    &mut sim,
                    &emitter,
                    STEP,
                    a,
                    a,
                    a.pose(),
                    a.pose(),
                    Quat::IDENTITY,
                    None,
                    true,
                    None,
                    1.0,
                    &mut random,
                    &EYE,
                );
            }
            sim.particles[0].position.z
        };
        assert!(fallen(GRAVITY_LOW) < 0.0);
        assert_eq!(fallen(GRAVITY_LOW), fallen(GRAVITY_HIGH));
        assert_eq!(fallen(0.0), 0.0);
        assert_eq!(fallen(-GRAVITY_LOW), 0.0);
        // `FLDZ; FCOMP; TEST AH, 0x1` at 0x0081B211 (`PhysicsParticleActor::Create` 0x0081AD50): gravity is disabled only
        // when 0 is not below the value, so a NaN keeps the scene's gravity, as a value above 0 does.
        assert_eq!(fallen(f32::NAN), fallen(GRAVITY_LOW));
    }

    /// Fixture: a physics burst of one at speed `speed` with the gravity value `gravity`.
    fn physics_burst(speed: f32, gravity: f32) -> Emitter {
        Emitter {
            is_physics_emitter: true,
            initial_speed: speed,
            gravity_multiplier: gravity,
            ..burst(1.0)
        }
    }

    /// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (Create's `FromTranslation` of the particle, 0x0081B08A): the
    /// actor starts at the particle's birth place. Unmoving and with no gravity, the next step leaves it there.
    #[test]
    fn create_physics_actor_starts_the_actor_at_the_particles_place() {
        let emitter = physics_burst(0.0, 0.0);
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        let mut random = Lcg::default();
        emitting_step(&mut sim, &emitter, STEP, at_x(3.0), at_x(3.0), &mut random);
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].position, Vec3::new(3.0, 0.0, 0.0));
        emitting_step(&mut sim, &emitter, STEP, at_x(3.0), at_x(3.0), &mut random);
        assert_eq!(sim.particles[0].position, Vec3::new(3.0, 0.0, 0.0));
    }

    /// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (the particle's +0x10 passed to Create, set by slot 0xE0 at
    /// 0x0081B20F): the actor's velocity is the particle's birth velocity, here 2 along the node's z, so with no gravity
    /// the next step of 0.1 moves it 0.2 up.
    #[test]
    fn create_physics_actor_gives_the_actor_the_birth_velocity() {
        let emitter = physics_burst(2.0, 0.0);
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        let mut random = Lcg::default();
        emitting_step(&mut sim, &emitter, STEP, at_x(0.0), at_x(0.0), &mut random);
        assert_eq!(sim.particles[0].body, Vec3::new(0.0, 0.0, 2.0));
        emitting_step(&mut sim, &emitter, STEP, at_x(0.0), at_x(0.0), &mut random);
        let p = sim.particles[0];
        assert!(
            (p.position - Vec3::new(0.0, 0.0, 0.2)).length() < 1e-6,
            "{:?}",
            p.position
        );
        assert_eq!(p.body, Vec3::new(0.0, 0.0, 2.0));
    }

    /// Fixture: a level that answers every sweep with `hit` and records each sweep's radius.
    struct Recording {
        hit: Option<(Vec3, Vec3)>,
        radii: std::cell::RefCell<Vec<f32>>,
    }

    impl ParticleScene for Recording {
        fn particle_sweep(&self, _: Vec3, _: Vec3, radius: f32) -> Option<(Vec3, Vec3)> {
            self.radii.borrow_mut().push(radius);
            self.hit
        }
        fn particle_touches(&self, _: Vec3, _: f32) -> bool {
            false
        }
        fn splat_ground(&self, _: Vec3) -> Option<f32> {
            None
        }
    }

    /// Fixture: one step of `h` of the physics emitter `emitter` over `particles`, emitting nothing, against `ground`.
    fn physics_step_against(
        emitter: &Emitter,
        particles: Vec<Particle>,
        h: f32,
        ground: &dyn ParticleScene,
    ) -> EmitterSim {
        let mut sim = EmitterSim::bare(emitter);
        sim.particles = particles;
        let a = Default::default();
        step_emitter(
            &mut sim,
            emitter,
            h,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            Some(ground),
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        sim
    }

    /// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (the float 0.1 at 0x00AE7BD8, pushed at 0x0055410E): the
    /// actor is a sphere of 0.1 as made, so a particle's first step sweeps 0.1 whatever its age map gives; a later step
    /// sweeps the fill's radius.
    #[test]
    fn create_physics_actor_makes_a_sphere_of_a_tenth() {
        let ground = Recording {
            hit: None,
            radii: Default::default(),
        };
        let emitter = physics_emitter();
        physics_step_against(&emitter, vec![tagged(0.01, false)], STEP, &ground);
        let mut older = tagged(0.01, false);
        older.age = 1.0;
        physics_step_against(&emitter, vec![older], STEP, &ground);
        let radii = ground.radii.borrow();
        assert_eq!(radii[0], 0.1);
        assert_ne!(radii[1], 0.1);
    }

    /// `PhysicsSpriteParticle::CreatePhysicsActor` 0x00554080 (0x00554131-0x00554153): with CanParticlesSplat (blueprint
    /// +0x20C) the actor is in group 6, the one that reports a contact, so a touch lands the particle (aged -1, to go);
    /// without it the actor is in group 1 and the particle bounces on, alive, at the touch.
    #[test]
    fn create_physics_actor_lands_only_a_splatting_emitters_particles() {
        let centre = Vec3::new(0.0, 0.0, 0.5);
        let ground = Recording {
            hit: Some((centre, Vec3::Z)),
            radii: Default::default(),
        };
        let touched = |can_particles_splat: bool| {
            let emitter = Emitter {
                can_particles_splat,
                ..physics_emitter()
            };
            let mut p = tagged(0.01, false);
            p.age = 1.0;
            physics_step_against(&emitter, vec![p], STEP, &ground).particles[0]
        };
        assert_eq!(touched(true).age, -1.0);
        let bounced = touched(false);
        assert!(bounced.age > 0.0);
        assert_eq!(bounced.position, centre);
    }

    /// One burst particle of an emitter turned by `now`, and the stream after its birth.
    fn born_once(roll_axis: [f32; 3], model: &str, now: NodeFrame) -> (Particle, u32) {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 1.0,
            life: LIFE,
            mesh_particle_model: model.to_string(),
            mesh_roll_axis: roll_axis,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        let mut random = Lcg::default();
        step_emitter(
            &mut sim,
            &emitter,
            STEP,
            now,
            now,
            now.pose(),
            now.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        (sim.particles[0], random.0)
    }

    /// `MeshParticle::InitRoll` 0x005AC9A0: a mesh particle's roll axis is the RollAxis turned by the emitter's rotation
    /// (`Quaternion::RotateVector` 0x004CB6D0), not normalised; an unturned emitter leaves it as authored.
    #[test]
    fn init_roll_turns_the_roll_axis_by_the_emitters_rotation() {
        let (p, _) = born_once([1.0, 0.0, 0.0], "spark", Default::default());
        assert_eq!(p.axes.a, Vec3::X);
        let quarter = from_rotation_z(std::f32::consts::FRAC_PI_2);
        let (p, _) = born_once([1.0, 0.0, 0.0], "spark", quarter);
        assert!((p.axes.a - Vec3::Y).length() < 1e-5, "{:?}", p.axes.a);
        let (p, _) = born_once([2.0, 0.0, 0.0], "spark", quarter);
        assert!((p.axes.a - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5, "{:?}", p.axes.a);
    }

    /// `MeshParticle::InitRoll` 0x005AC9A0: turning the axis draws nothing; a mesh particle's birth takes the same draws
    /// as any other's.
    #[test]
    fn init_roll_turning_the_axis_draws_nothing() {
        let quarter = from_rotation_z(std::f32::consts::FRAC_PI_2);
        let (_, mesh) = born_once([1.0, 0.0, 0.0], "spark", quarter);
        let (_, sprite) = born_once([1.0, 0.0, 0.0], "", quarter);
        assert_eq!(mesh, sprite);
    }

    /// Fixture: a physics particle tagged by its inverse life (which a step leaves alone), dead when `dead`.
    fn tagged(tag: f32, dead: bool) -> Particle {
        Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age: if dead { -1.0 } else { 0.0 },
            inv_life: tag,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: crate::rendering::particle_orientation::Axes::default(),
        }
    }

    /// Fixture: one step of a physics emitter emitting nothing over `particles`; their tags after it, in slot order.
    fn tags_after_a_step(particles: Vec<Particle>) -> Vec<f32> {
        let emitter = Emitter {
            life: LIFE,
            is_physics_emitter: true,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = particles;
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            STEP,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        sim.particles.iter().map(|p| p.inv_life).collect()
    }

    /// `RemoveParticleSwapLast` 0x005521E0: a removed particle that is not the last has the last one copied whole into
    /// its slot (0x0055221E), and the count drops by one (SetSize 0x00552180).
    #[test]
    fn remove_particle_swap_last_moves_the_last_into_the_slot() {
        let tags = tags_after_a_step(vec![
            tagged(0.01, false),
            tagged(0.02, true),
            tagged(0.03, false),
            tagged(0.04, false),
        ]);
        assert_eq!(tags, vec![0.01, 0.04, 0.03]);
    }

    /// `RemoveParticleSwapLast` 0x005521E0: the particles other than the removed and the last keep their slots and
    /// their values.
    #[test]
    fn remove_particle_swap_last_leaves_the_others_in_place() {
        let tags = tags_after_a_step(vec![
            tagged(0.01, true),
            tagged(0.02, false),
            tagged(0.03, false),
            tagged(0.04, false),
            tagged(0.05, false),
        ]);
        assert_eq!(tags, vec![0.05, 0.02, 0.03, 0.04]);
    }

    /// `RemoveParticleSwapLast` 0x005521E0: the last particle removed (the JZ at 0x00552202) is just dropped, the
    /// others staying in order.
    #[test]
    fn remove_particle_swap_last_drops_the_last_alone() {
        let tags = tags_after_a_step(vec![tagged(0.01, false), tagged(0.02, false), tagged(0.03, true)]);
        assert_eq!(tags, vec![0.01, 0.02]);
    }

    /// Fixture: one step of `h` of the physics emitter `emitter`, emitting nothing, over `particles`.
    fn physics_step(emitter: &Emitter, particles: Vec<Particle>, h: f32) -> EmitterSim {
        let mut sim = EmitterSim::bare(emitter);
        sim.particles = particles;
        let a = Default::default();
        step_emitter(
            &mut sim,
            emitter,
            h,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        sim
    }

    /// Fixture: a physics emitter.
    fn physics_emitter() -> Emitter {
        Emitter {
            life: LIFE,
            is_physics_emitter: true,
            ..Emitter::default()
        }
    }

    /// `SpawnParticle` 0x005525B0 (the JNC at 0x005525C3): an emitter holding 256 particles spawns none; below that each
    /// spawn adds one, up to 256.
    #[test]
    fn spawn_particle_holds_at_most_256() {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 5.0,
            life: LIFE,
            ..Emitter::default()
        };
        let born = |held: usize| {
            let mut sim = EmitterSim::bare(&emitter);
            sim.armed = true;
            sim.particles = vec![tagged(0.01, false); held];
            let a = Default::default();
            step_emitter(
                &mut sim,
                &emitter,
                STEP,
                a,
                a,
                a.pose(),
                a.pose(),
                Quat::IDENTITY,
                None,
                true,
                None,
                1.0,
                &mut Lcg::default(),
                &EYE,
            );
            sim.particles.len()
        };
        assert_eq!(born(256), 256);
        assert_eq!(born(254), 256);
        assert_eq!(born(10), 15);
    }

    /// `UpdateParticles` 0x005523E0 calls `UpdateSplats` 0x005411B0 first: the splats already there age by the step and go
    /// past their life.
    #[test]
    fn update_particles_ages_the_splats() {
        let emitter = Emitter {
            splat: Some(Splat {
                width: 1.0,
                height: 1.0,
                samples_width: 2,
                samples_height: 2,
                life: 0.15,
                ..Splat::default()
            }),
            ..physics_emitter()
        };
        let mut sim = EmitterSim::bare(&emitter);
        spawn_splat(
            &mut sim.splats,
            emitter.splat.as_ref().unwrap(),
            Vec3::ZERO,
            None,
            &mut Lcg::default(),
        );
        assert_eq!(sim.splats.len(), 1);
        let a = Default::default();
        let mut random = Lcg::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.splats.len(), 1);
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert!(sim.splats.is_empty());
    }

    /// `UpdateParticles` 0x005523E0 (0x00552472-0x00552483): an age of 0 or more grows by the step; a NaN age neither
    /// grows nor kills (both tests unordered).
    #[test]
    fn update_particles_ages_a_particle_from_zero() {
        let sim = physics_step(&physics_emitter(), vec![tagged(0.01, false)], 0.25);
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].age, 0.25);
        let mut nan = tagged(0.01, false);
        nan.age = f32::NAN;
        let sim = physics_step(&physics_emitter(), vec![nan], 0.25);
        assert_eq!(sim.particles.len(), 1);
        assert!(sim.particles[0].age.is_nan());
    }

    /// `UpdateParticles` 0x005523E0 (0x005524A9-0x005524C4): age times inverse life reaching 1 removes the particle, and the
    /// last, swapped into its slot, is aged in the same pass.
    #[test]
    fn update_particles_removes_at_the_end_of_life_and_updates_the_swapped_one() {
        let mut ending = tagged(2.0, false);
        ending.age = 0.25;
        let mut last = tagged(0.01, false);
        last.age = 0.5;
        let sim = physics_step(&physics_emitter(), vec![ending, last], 0.25);
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].inv_life, 0.01);
        assert_eq!(sim.particles[0].age, 0.75);
    }

    /// `UpdateParticles` 0x005523E0 (0x00552400-0x00552438, 0x005524F6): the frame moves on by fps * dt / (rows * columns)
    /// with a flipbook type, and not at all with type 0.
    #[test]
    fn update_particles_moves_the_frame_only_with_a_flipbook_type() {
        let flipbook = |flipbook_type: u32| Emitter {
            flipbook_type,
            flipbook_frames_per_second: 4.0,
            flipbook_rows: 2,
            flipbook_columns: 2,
            ..physics_emitter()
        };
        let sim = physics_step(&flipbook(1), vec![tagged(0.01, false)], 0.25);
        assert_eq!(sim.particles[0].frame, 0.25);
        let sim = physics_step(&flipbook(0), vec![tagged(0.01, false)], 0.25);
        assert_eq!(sim.particles[0].frame, 0.0);
    }

    /// `UpdateParticles` 0x005523E0: a survivor is moved by the physics (UpdateFromPhysics 0x00554220, the scene's gravity)
    /// and then turned (UpdateOrientation 0x0057C7B0, its spin into its angle).
    #[test]
    fn update_particles_runs_the_physics_then_the_orientation() {
        let emitter = Emitter {
            gravity_multiplier: 1.0,
            ..physics_emitter()
        };
        let mut p = tagged(0.01, false);
        p.age = 1.0;
        p.spin = 1.0;
        let sim = physics_step(&emitter, vec![p], 0.25);
        let p = sim.particles[0];
        assert!(
            (p.position.z + PARTICLE_GRAVITY * 0.25 * 0.25).abs() < 1e-5,
            "{}",
            p.position.z
        );
        assert!((p.body.z + PARTICLE_GRAVITY * 0.25).abs() < 1e-5, "{}", p.body.z);
        assert!((p.angle - 0.25 * std::f32::consts::TAU).abs() < 1e-5, "{}", p.angle);
    }

    /// Fixture: one step of 0.5 of a physics emitter with no gravity and a world axis acceleration of 1 along x, object
    /// space where `object_space`, its object turned by `orientation`, over one particle of `size` aged 1, at rest, its
    /// birth velocity 3 along z; the particle after it.
    fn accelerated(object_space: bool, orientation: Quat, size: f32) -> Particle {
        let emitter = Emitter {
            world_axis_acceleration: [1.0, 0.0, 0.0],
            object_space_acceleration: object_space,
            ..physics_emitter()
        };
        let mut p = tagged(0.01, false);
        p.age = 1.0;
        p.size = size;
        p.velocity = Vec3::new(0.0, 0.0, 3.0);
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![p];
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.5,
            a,
            a,
            a.pose(),
            a.pose(),
            orientation,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        sim.particles[0]
    }

    /// `UpdateFromPhysics` 0x00554220 (`PUSH 0x5` at 0x00554243, NX_ACCELERATION): the world acceleration is added to the
    /// actor as an acceleration, so its body gains it times the step, whatever the particle's size.
    #[test]
    fn update_from_physics_adds_the_world_acceleration_as_an_acceleration() {
        let small = accelerated(false, Quat::IDENTITY, 1.0);
        assert_eq!(small.body, Vec3::new(0.5, 0.0, 0.0));
        let large = accelerated(false, Quat::IDENTITY, 4.0);
        assert_eq!(large.body, small.body);
    }

    /// `UpdateFromPhysics` 0x00554220 adds the node's +0x3D0, which the physics emitter's update fills from +0x3C0 turned
    /// by the object's orientation for an object-space acceleration (0x00553844-0x0055388E), as it is otherwise.
    #[test]
    fn update_from_physics_turns_an_object_space_acceleration() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let turned = accelerated(true, quarter, 1.0);
        assert!(
            (turned.body - Vec3::new(0.0, 0.5, 0.0)).length() < 1e-6,
            "{:?}",
            turned.body
        );
        let world = accelerated(false, quarter, 1.0);
        assert_eq!(world.body, Vec3::new(0.5, 0.0, 0.0));
    }

    /// `UpdateFromPhysics` 0x00554220 (slot 0x8 at 0x0055425E, `GetTranslationDivW` 0x0053CA70): the particle's place is
    /// the actor's, which its body carries: from rest, the step's new body times the step.
    #[test]
    fn update_from_physics_takes_the_place_from_the_actor() {
        let p = accelerated(false, Quat::IDENTITY, 1.0);
        assert_eq!(p.position, Vec3::new(0.25, 0.0, 0.0));
    }

    /// `UpdateFromPhysics` 0x00554220 reads back only the pose: the particle's velocity keeps its birth value while the
    /// body's changes.
    #[test]
    fn update_from_physics_leaves_the_velocity_at_its_birth_value() {
        let p = accelerated(false, Quat::IDENTITY, 1.0);
        assert_eq!(p.velocity, Vec3::new(0.0, 0.0, 3.0));
        assert_ne!(p.body, Vec3::ZERO);
    }

    /// A sprite spawn with 256 alive does nothing (`SpawnParticle`'s full test, 0x00552AFE); below it, one is born. The
    /// spawn's place is drawn before (Update 0x00552CF0: the rand at 0x005533DA, then slot 0x98 at 0x0055346D), so each
    /// dropped spawn takes that one draw and no other.
    #[test]
    fn a_sprite_emitter_spawns_nothing_at_256() {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 3.0,
            life: 10.0,
            ..Emitter::default()
        };
        let alive = Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age: 0.0,
            inv_life: 0.1,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: crate::rendering::particle_orientation::Axes::default(),
        };
        let a = Default::default();
        let run = |alive_count: usize| {
            let mut sim = EmitterSim::bare(&emitter);
            sim.armed = true;
            sim.particles = vec![alive; alive_count];
            let mut random = Lcg::default();
            step_emitter(
                &mut sim,
                &emitter,
                0.1,
                a,
                a,
                a.pose(),
                a.pose(),
                Quat::IDENTITY,
                None,
                true,
                None,
                1.0,
                &mut random,
                &EYE,
            );
            (sim.particles.len(), random)
        };
        let spawns = run(0).0;
        let (count, random) = run(MOST_PARTICLES);
        assert_eq!(count, MOST_PARTICLES);
        // The burst's count, then each dropped spawn's place.
        let mut stepped = Lcg::default();
        for _ in 0..=spawns {
            stepped.raw();
        }
        assert_eq!(random.0, stepped.0);
        assert_eq!(run(MOST_PARTICLES - 1).0, MOST_PARTICLES);
    }

    /// A ribbon's burst of three on `alive` joints, its UV distribution `uv`: the joints after, its UV counter, the stream.
    fn ribbon_burst(alive: usize, uv: u32) -> (usize, i64, Lcg) {
        let emitter = Emitter {
            kind: 1,
            birth_rate: 3.0,
            life: 10.0,
            link_particles_together: true,
            uv_distribution_size: uv,
            ..Emitter::default()
        };
        let joint = Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age: 0.0,
            inv_life: 0.1,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: crate::rendering::particle_orientation::Axes::default(),
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        sim.particles = vec![joint; alive];
        let a = Default::default();
        let mut random = Lcg::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        (
            sim.particles.len(),
            sim.ribbon.as_ref().map_or(-2, |r| r.uv_count),
            random,
        )
    }

    /// The ring of 256 (`NextRingIndex` 0x00584920): the next tail at the head drops the spawn (0x00584AC9), so 255 joints at
    /// most, and a dropped spawn draws only its place, which Update draws before the spawn (0x005533DA, slot 0x98 at
    /// 0x0055346D).
    #[test]
    fn a_full_ribbon_ring_drops_the_spawn_and_draws_only_its_place() {
        let spawns = ribbon_burst(0, 0).0;
        let (count, _, random) = ribbon_burst(MOST_LINKED, 0);
        assert_eq!(count, MOST_LINKED);
        let mut stepped = Lcg::default();
        // The burst's count, then each dropped spawn's place.
        for _ in 0..=spawns {
            stepped.raw();
        }
        assert_eq!(random.0, stepped.0);
        assert_eq!(
            ribbon_burst(MOST_LINKED - 1, 0).0,
            MOST_LINKED,
            "one more fits, the rest are dropped"
        );
    }

    /// The UV counter steps modulo UVDistributionSize before the full test (0x00584AA6-0x00584AC3): a dropped spawn counts;
    /// with a size of 0 it is left.
    #[test]
    fn the_ribbon_uv_counter_steps_for_a_dropped_spawn() {
        // Three dropped spawns from -1 (the first spawn is 0): 0, 1, 2.
        assert_eq!(ribbon_burst(MOST_LINKED, 4).1, 2);
        // Modulo 2: 0, 1, 0.
        assert_eq!(ribbon_burst(MOST_LINKED, 2).1, 0);
        assert_eq!(ribbon_burst(MOST_LINKED, 0).1, -1);
    }

    /// Fixture: a sprite emitter (no physics, no ribbon).
    fn sprite_emitter() -> Emitter {
        Emitter {
            life: LIFE,
            ..Emitter::default()
        }
    }

    /// Fixture: a sprite particle tagged by its inverse life, of age `age`, moving along x at `vx`.
    fn sprite(tag: f32, age: f32, vx: f32) -> Particle {
        Particle {
            velocity: Vec3::new(vx, 0.0, 0.0),
            body: Vec3::new(vx, 0.0, 0.0),
            age,
            ..tagged(tag, false)
        }
    }

    /// Fixture: one step of `h` of the sprite emitter `emitter`, emitting nothing, over `particles`.
    fn sprite_step(emitter: &Emitter, particles: Vec<Particle>, h: f32) -> EmitterSim {
        let mut sim = EmitterSim::bare(emitter);
        sim.particles = particles;
        let a = Default::default();
        step_emitter(
            &mut sim,
            emitter,
            h,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        sim
    }

    /// `UpdateParticles` 0x005528E0 calls `UpdateSplats` 0x005411B0 first (0x005528F3): a sprite emitter's splats age by
    /// the step and go past their life.
    #[test]
    fn sprite_update_particles_ages_the_splats_first() {
        let emitter = Emitter {
            splat: Some(Splat {
                width: 1.0,
                height: 1.0,
                samples_width: 2,
                samples_height: 2,
                life: 0.15,
                ..Splat::default()
            }),
            ..sprite_emitter()
        };
        let mut sim = EmitterSim::bare(&emitter);
        spawn_splat(
            &mut sim.splats,
            emitter.splat.as_ref().unwrap(),
            Vec3::ZERO,
            None,
            &mut Lcg::default(),
        );
        let a = Default::default();
        let mut random = Lcg::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.splats.len(), 1);
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert!(sim.splats.is_empty());
    }

    /// `UpdateParticles` 0x005528E0 (0x0055296A-0x0055297F): an age of 0 or more, 0 and -0 included, grows by the step.
    #[test]
    fn sprite_update_particles_ages_from_zero() {
        let sim = sprite_step(
            &sprite_emitter(),
            vec![sprite(0.01, 0.0, 0.0), sprite(0.01, 0.5, 0.0), sprite(0.01, -0.0, 0.0)],
            0.25,
        );
        let ages: Vec<f32> = sim.particles.iter().map(|p| p.age).collect();
        assert_eq!(ages, vec![0.25, 0.75, 0.25]);
    }

    /// `UpdateParticles` 0x005528E0 (the JZ at 0x00552A10): a removed particle that is the last one is dropped alone,
    /// the others staying in their slots.
    #[test]
    fn sprite_update_particles_drops_a_dead_last_alone() {
        let sim = sprite_step(
            &sprite_emitter(),
            vec![sprite(0.01, 0.0, 0.0), sprite(0.02, 0.0, 0.0), sprite(0.03, -1.0, 0.0)],
            0.25,
        );
        let tags: Vec<f32> = sim.particles.iter().map(|p| p.inv_life).collect();
        assert_eq!(tags, vec![0.01, 0.02]);
    }

    /// `UpdateParticles` 0x005528E0 (0x00552976, 0x005529EF, 0x00552A02): a NaN age neither grows nor kills, every test
    /// on it unordered.
    #[test]
    fn sprite_update_particles_leaves_a_nan_age_alive() {
        let sim = sprite_step(&sprite_emitter(), vec![sprite(0.01, f32::NAN, 0.0)], 0.25);
        assert_eq!(sim.particles.len(), 1);
        assert!(sim.particles[0].age.is_nan());
    }

    /// `UpdateParticles` 0x005528E0 (0x005529E7-0x005529EF): a negative age removes the particle.
    #[test]
    fn sprite_update_particles_removes_a_negative_age() {
        let sim = sprite_step(
            &sprite_emitter(),
            vec![sprite(0.01, -1.0, 0.0), sprite(0.02, 0.0, 0.0)],
            0.25,
        );
        let tags: Vec<f32> = sim.particles.iter().map(|p| p.inv_life).collect();
        assert_eq!(tags, vec![0.02]);
    }

    /// `UpdateParticles` 0x005528E0 (0x005529F1-0x00552A02): age times inverse life at 1 or more removes the particle;
    /// below 1 it lives, and so with a NaN product.
    #[test]
    fn sprite_update_particles_removes_at_the_end_of_life() {
        // 0.25 + 0.25 = 0.5 aged: x 2 is 1 (dies), x 4 is 2 (dies), x 1 is 0.5 (lives), x NaN lives. Each death takes
        // the last into its slot (0x00552A04-0x00552A2B): the NaN one into the first, then the 1 one into the second.
        let sim = sprite_step(
            &sprite_emitter(),
            vec![
                sprite(2.0, 0.25, 0.0),
                sprite(4.0, 0.25, 0.0),
                sprite(1.0, 0.25, 0.0),
                sprite(f32::NAN, 0.25, 0.0),
            ],
            0.25,
        );
        assert_eq!(sim.particles.len(), 2);
        assert!(sim.particles[0].inv_life.is_nan());
        assert_eq!(sim.particles[1].inv_life, 1.0);
    }

    /// `UpdateParticles` 0x005528E0 (0x00552A04-0x00552A2B, 0x005529C3-0x005529DD): the last particle is copied into a
    /// removed one's slot, the count drops by one, and the moved one is aged in the same step.
    #[test]
    fn sprite_update_particles_swaps_the_last_in_and_updates_it() {
        let sim = sprite_step(
            &sprite_emitter(),
            vec![
                sprite(0.01, 0.0, 0.0),
                sprite(0.02, -1.0, 0.0),
                sprite(0.03, 0.0, 0.0),
                sprite(0.04, 0.5, 0.0),
            ],
            0.25,
        );
        let tags: Vec<f32> = sim.particles.iter().map(|p| p.inv_life).collect();
        assert_eq!(tags, vec![0.01, 0.04, 0.03]);
        assert_eq!(sim.particles[1].age, 0.75);
    }

    /// `UpdateParticles` 0x005528E0: the particle swapped into a removed one's slot is moved once in the step, not twice,
    /// and the removed one is not moved (the removal path skips 0x00552A33-0x00552A6E).
    #[test]
    fn sprite_update_particles_moves_the_swapped_one_once() {
        let sim = sprite_step(
            &sprite_emitter(),
            vec![sprite(0.01, -1.0, 1.0), sprite(0.02, 0.0, 1.0)],
            0.25,
        );
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].inv_life, 0.02);
        assert!(
            (sim.particles[0].position.x - 0.25).abs() < 1e-6,
            "{}",
            sim.particles[0].position.x
        );
    }

    /// `UpdateParticles` 0x005528E0: a live particle is moved by `SpriteParticle::Update` 0x0057BF30 (its velocity times
    /// the step) and turned by `UpdateOrientation` 0x0057C7B0 (its spin into its angle).
    #[test]
    fn sprite_update_particles_runs_update_then_orientation() {
        let mut p = sprite(0.01, 0.0, 2.0);
        p.spin = 1.0;
        let sim = sprite_step(&sprite_emitter(), vec![p], 0.25);
        let p = sim.particles[0];
        assert!((p.position.x - 0.5).abs() < 1e-6, "{}", p.position.x);
        assert!((p.angle - 0.25 * std::f32::consts::TAU).abs() < 1e-5, "{}", p.angle);
    }

    /// Fixture: a sprite emitter with a flipbook of `flipbook_type`, 4 frames a second, `rows` by `columns`.
    fn sprite_flipbook(flipbook_type: u32, rows: u32, columns: u32) -> Emitter {
        Emitter {
            flipbook_type,
            flipbook_frames_per_second: 4.0,
            flipbook_rows: rows,
            flipbook_columns: columns,
            ..sprite_emitter()
        }
    }

    /// `UpdateParticles` 0x005528E0 (0x0055290D-0x0055293C, 0x00552A63-0x00552A6E): with a flipbook type a live particle's
    /// frame moves on by fps * dt / (rows * columns) each step.
    #[test]
    fn sprite_update_particles_moves_the_frame_with_a_flipbook_type() {
        let sim = sprite_step(&sprite_flipbook(1, 2, 4), vec![sprite(0.01, 0.0, 0.0)], 0.5);
        assert_eq!(sim.particles[0].frame, 0.25);
    }

    /// `UpdateParticles` 0x005528E0 (0x005528F8-0x0055290B): flipbook type 0 leaves the frame where it is.
    #[test]
    fn sprite_update_particles_leaves_the_frame_with_flipbook_type_zero() {
        let mut p = sprite(0.01, 0.0, 0.0);
        p.frame = 3.0;
        let sim = sprite_step(&sprite_flipbook(0, 2, 4), vec![p], 0.5);
        assert_eq!(sim.particles[0].frame, 3.0);
    }

    /// `UpdateParticles` 0x005528E0 (0x00552925-0x0055293A): the divisor is the rows times the columns unclamped, so a
    /// sheet with no rows or no columns divides by 0: infinite with frames a second above 0, NaN with none.
    #[test]
    fn sprite_update_particles_divides_by_the_raw_cell_count() {
        let sim = sprite_step(&sprite_flipbook(1, 0, 4), vec![sprite(0.01, 0.0, 0.0)], 0.5);
        assert_eq!(sim.particles[0].frame, f32::INFINITY);
        let sim = sprite_step(&sprite_flipbook(1, 3, 0), vec![sprite(0.01, 0.0, 0.0)], 0.5);
        assert_eq!(sim.particles[0].frame, f32::INFINITY);
        let still = Emitter {
            flipbook_frames_per_second: 0.0,
            ..sprite_flipbook(1, 0, 0)
        };
        let sim = sprite_step(&still, vec![sprite(0.01, 0.0, 0.0)], 0.5);
        assert!(sim.particles[0].frame.is_nan());
    }

    /// `UpdateParticles` 0x005528E0: the death test (0x005529E7) comes before `SpriteParticle::Update` (0x00552A49), so a
    /// particle Update ages to -1 on a target hit stays to the end of that step and goes at the next.
    #[test]
    fn sprite_update_particles_removes_a_target_hit_at_the_next_step() {
        let emitter = Emitter {
            target_attraction: 1.0,
            target_radius: -1.0,
            kill_particle_when_target_hit: true,
            ..sprite_emitter()
        };
        let mut sim = EmitterSim::bare(&emitter);
        let mut p = sprite(0.01, 0.0, -1.0);
        p.position = Vec3::new(0.05, 0.0, 0.0);
        sim.particles = vec![p];
        let a = Default::default();
        let mut random = Lcg::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            Some(Vec3::ZERO),
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].age, -1.0);
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            Some(Vec3::ZERO),
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert!(sim.particles.is_empty());
    }

    /// Fixture: an emitter's place, `x` along the level's x.
    fn at_x(x: f32) -> NodeFrame {
        from_translation(Vec3::new(x, 0.0, 0.0))
    }

    /// Fixture: a burst of `count` (kind 1, no range: the count is the rate, truncated).
    fn burst(count: f32) -> Emitter {
        Emitter {
            kind: 1,
            birth_rate: count,
            life: LIFE,
            ..Emitter::default()
        }
    }

    /// Fixture: one emitting step of `h` from `from` to `to`, with the stream `random`.
    fn emitting_step(
        sim: &mut EmitterSim,
        emitter: &Emitter,
        h: f32,
        from: NodeFrame,
        to: NodeFrame,
        random: &mut Lcg,
    ) {
        let a = Default::default();
        step_emitter(
            sim,
            emitter,
            h,
            from,
            to,
            a,
            a,
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            random,
            &EYE,
        );
    }

    use WorldShape;

    /// Fixture: a sphere of no radius at `x` along the level's x, of `volume`: a birth on it lands on that point.
    fn point_shape(x: f32, volume: f32) -> WorldShape {
        WorldShape {
            kind: ShapeKind::Sphere,
            a: Vec3::new(x, 0.0, 0.0),
            b: Vec3::new(x, 0.0, 0.0),
            radius: 0.0,
            half: Vec3::ZERO,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            volume,
        }
    }

    /// Fixture: an armed burst of `count` born on `shapes` (the owner's own, inside, along the emitter's z), the shares
    /// starting at `shares`.
    fn on_bound_shapes(count: f32, shapes: Vec<WorldShape>, shares: Vec<f32>) -> (EmitterSim, Emitter) {
        let emitter = Emitter {
            attachment: Some(Attachment {
                kind: 1,
                surface: false,
                use_normal: false,
            }),
            ..burst(count)
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        sim.shapes = shapes;
        sim.shares = shares;
        (sim, emitter)
    }

    /// `Update` 0x005534C0: the particles update (slot 0xA0, 0x005538AA) before the step's births (0x005538EC on): one
    /// alive at the step's start ages by it, one born in it is not aged.
    #[test]
    fn update_moves_the_particles_before_the_births() {
        let emitter = burst(1.0);
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        sim.particles = vec![sprite(0.01, 0.5, 0.0)];
        emitting_step(&mut sim, &emitter, 0.25, at_x(0.0), at_x(0.0), &mut Lcg::default());
        assert_eq!(sim.particles.len(), 2);
        assert_eq!(sim.particles[0].age, 0.75);
        assert_eq!(sim.particles[1].age, 0.0);
    }

    /// `Update` 0x005534C0 (0x005538BD-0x005538C1): with the emit bit clear the step neither counts nor spawns, so an
    /// armed burst stays armed; what is alive still ages.
    #[test]
    fn update_with_the_emit_bit_clear_spawns_nothing_and_keeps_the_burst_armed() {
        let emitter = burst(3.0);
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        sim.particles = vec![sprite(0.01, 0.5, 0.0)];
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.25,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
            &EYE,
        );
        assert!(sim.armed);
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].age, 0.75);
    }

    /// `Update` 0x005534C0 (0x00553BAA-0x00553C35): a birth on no shape is at previous + move * u, `u` the spawn stream's
    /// next bits over 32767 (`RandomUnitFloat`'s scale), the draw after the burst's.
    #[test]
    fn update_places_a_birth_at_the_draw_over_32767_along_the_move() {
        let emitter = burst(1.0);
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        let mut expected = Lcg::default();
        expected.raw();
        let bits = expected.raw();
        emitting_step(&mut sim, &emitter, 0.1, at_x(1.0), at_x(4.0), &mut Lcg::default());
        let u = crate::rendering::emitter::random_unit_float(bits);
        assert_eq!(sim.particles[0].position.x, 1.0 + 3.0 * u);
    }

    /// `Update` 0x005534C0 (0x00553B28-0x00553BA8): a linked emitter born by the metre lays its n-th of count joints at
    /// previous + (n * move) * (1 / count), the reciprocal a float (Vector3::DivideScalar 0x004D47E0), the last on its
    /// place.
    #[test]
    fn update_lays_a_linked_metre_emitters_joints_evenly() {
        // 2 m at 1.75 a metre: 3 joints.
        let emitter = Emitter {
            birth_rate: 1.75,
            birth_rate_per_meter: true,
            link_particles_together: true,
            life: LIFE,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        emitting_step(&mut sim, &emitter, 0.1, at_x(1.0), at_x(3.0), &mut Lcg::default());
        let xs: Vec<f32> = sim.particles.iter().map(|p| p.position.x).collect();
        let reciprocal = 1.0 / 3.0_f32;
        assert_eq!(
            xs,
            vec![1.0 + 2.0 * reciprocal, 1.0 + 4.0 * reciprocal, 1.0 + 6.0 * reciprocal]
        );
        assert_eq!(xs[2], 3.0);
    }

    /// `Update` 0x005534C0 (0x005539E2-0x00553A17): each shape's share gains count * (its volume / the total).
    #[test]
    fn update_splits_the_count_over_the_shapes_by_volume() {
        let (mut sim, emitter) =
            on_bound_shapes(8.0, vec![point_shape(0.0, 1.0), point_shape(10.0, 3.0)], vec![0.0, 0.0]);
        emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(0.0), &mut Lcg::default());
        let near = sim.particles.iter().filter(|p| p.position.x == 0.0).count();
        let far = sim.particles.iter().filter(|p| p.position.x == 10.0).count();
        assert_eq!((near, far), (2, 6));
    }

    /// `Update` 0x005534C0 (0x00553A1A-0x00553A23): a share gives births only past 1; one of exactly 1 waits, kept, and
    /// gives at the next step.
    #[test]
    fn update_holds_a_share_of_exactly_one() {
        let (mut sim, emitter) =
            on_bound_shapes(2.0, vec![point_shape(0.0, 1.0), point_shape(10.0, 1.0)], vec![0.0, 0.0]);
        let mut random = Lcg::default();
        emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(0.0), &mut random);
        assert!(sim.particles.is_empty());
        assert_eq!(sim.shares, vec![1.0, 1.0]);
        sim.armed = true;
        emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(0.0), &mut random);
        assert_eq!(sim.particles.len(), 4);
        assert_eq!(sim.shares, vec![0.0, 0.0]);
    }

    /// `Update` 0x005534C0 (0x00553A29-0x00553A51): a share past 1 gives its truncated whole, which it loses.
    #[test]
    fn update_spawns_a_shares_whole_and_keeps_the_rest() {
        let (mut sim, emitter) = on_bound_shapes(3.0, vec![point_shape(0.0, 1.0)], vec![0.5]);
        emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(0.0), &mut Lcg::default());
        assert_eq!(sim.particles.len(), 3);
        assert_eq!(sim.shares, vec![0.5]);
    }

    /// `Update` 0x005534C0 (0x00553A60-0x00553A99): a birth on a shape is placed by the shape, not along the move.
    #[test]
    fn update_places_a_shape_birth_on_the_shape() {
        let (mut sim, emitter) = on_bound_shapes(2.0, vec![point_shape(10.0, 1.0)], vec![0.0]);
        emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(5.0), &mut Lcg::default());
        assert_eq!(sim.particles.len(), 2);
        assert!(sim.particles.iter().all(|p| p.position.x == 10.0));
    }

    /// `BindToPhysicsShapes` 0x005420F0 (0x0054220A-0x0054220C): a record is bound with a carry of 0, so its first step's
    /// share is that step's alone: 3 births on a lone shape give 3, nothing left over.
    #[test]
    fn bind_to_physics_shapes_starts_a_records_carry_at_zero() {
        let (mut sim, emitter) = on_bound_shapes(3.0, vec![point_shape(0.0, 1.0)], vec![0.0]);
        emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(0.0), &mut Lcg::default());
        assert_eq!(sim.particles.len(), 3);
        assert_eq!(sim.shares, vec![0.0]);
    }

    /// `BindToPhysicsShapes` 0x005420F0 (0x00542199-0x0054219F, the `FADD` into +0x4D4): a later binding appends its record
    /// beside those already bound, which keep their carries, and its volume joins the total. A record of carry 0.5 and a
    /// new one, each of volume 1 of 2, under 3 births: 3 * 1/2 + 0.5 = 2 births on the first, 1.5 on the new one, 1 born.
    #[test]
    fn bind_to_physics_shapes_appends_beside_the_bound_records() {
        let (mut sim, emitter) = on_bound_shapes(3.0, vec![point_shape(0.0, 1.0)], vec![0.5]);
        sim.shapes.push(point_shape(10.0, 1.0));
        sim.shares.push(0.0);
        emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(0.0), &mut Lcg::default());
        let near = sim.particles.iter().filter(|p| p.position.x == 0.0).count();
        let far = sim.particles.iter().filter(|p| p.position.x == 10.0).count();
        assert_eq!((near, far), (2, 1));
        assert_eq!(sim.shares, vec![0.0, 0.5]);
    }

    /// Fixture: one emitting step of a burst of 2 at speed 1, bound to a unit sphere at x 10 with the record's surface and
    /// use-normal bytes `surface` and `use_normal`; its births.
    fn born_on_a_unit_sphere(surface: bool, use_normal: bool) -> Vec<Particle> {
        let emitter = Emitter {
            attachment: Some(Attachment {
                kind: 1,
                surface,
                use_normal,
            }),
            initial_speed: 1.0,
            ..burst(2.0)
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        sim.shapes = vec![WorldShape {
            radius: 1.0,
            ..point_shape(10.0, 1.0)
        }];
        sim.shares = vec![0.0];
        emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(0.0), &mut Lcg::default());
        sim.particles
    }

    /// `BindToPhysicsShapes` 0x005420F0 (0x00542243, 0x0054227B): the record keeps the caller's surface byte (+8) and
    /// use-normal byte (+9). With the surface byte a birth lies on the sphere's surface; with the use-normal byte it flies
    /// along the shape's normal there, without it along the node's z.
    #[test]
    fn bind_to_physics_shapes_keeps_the_surface_and_normal_bytes() {
        let centre = Vec3::new(10.0, 0.0, 0.0);
        let along_normal = born_on_a_unit_sphere(true, true);
        assert_eq!(along_normal.len(), 2);
        for p in &along_normal {
            let out = p.position - centre;
            assert!((out.length() - 1.0).abs() < 1e-4, "{:?}", p.position);
            assert!((p.velocity - out).length() < 1e-4, "{:?} {:?}", p.velocity, out);
        }
        let along_z = born_on_a_unit_sphere(true, false);
        assert_eq!(along_z.len(), 2);
        for p in &along_z {
            assert!(((p.position - centre).length() - 1.0).abs() < 1e-4, "{:?}", p.position);
            assert!((p.velocity - Vec3::Z).length() < 1e-4, "{:?}", p.velocity);
        }
    }

    /// `Update` 0x005534C0: a ribbon's UV counter moves on for every spawn of the count, the dropped ones too (its full
    /// test comes after it).
    #[test]
    fn update_moves_a_ribbons_uv_counter_for_every_spawn() {
        let emitter = Emitter {
            link_particles_together: true,
            uv_distribution_size: 7,
            ..burst(10.0)
        };
        let uv_after = |held: usize| {
            let mut sim = EmitterSim::bare(&emitter);
            sim.armed = true;
            sim.particles = vec![sprite(0.01, 0.0, 0.0); held];
            emitting_step(&mut sim, &emitter, 0.1, at_x(0.0), at_x(0.0), &mut Lcg::default());
            (sim.particles.len(), sim.ribbon.as_ref().map(|r| r.uv_count))
        };
        // From -1, ten spawns: 9 mod 7.
        assert_eq!(uv_after(0), (10, Some(2)));
        assert_eq!(uv_after(MOST_LINKED - 5), (MOST_LINKED, Some(2)));
        assert_eq!(uv_after(MOST_LINKED), (MOST_LINKED, Some(2)));
    }

    /// `OnContact` 0x00554280 marks the particle (+0x75, 0x0055428D), and the emitter's next particle update removes it
    /// (0x00552482-0x0055248A): a landed physics particle, aged -1 here, is gone after the next step.
    #[test]
    fn on_contact_a_landed_particle_goes_at_the_next_update() {
        let mut landed = tagged(0.01, true);
        landed.position = Vec3::new(1.0, 2.0, 3.0);
        let sim = physics_step(&physics_emitter(), vec![landed, tagged(0.02, false)], STEP);
        let tags: Vec<f32> = sim.particles.iter().map(|p| p.inv_life).collect();
        assert_eq!(tags, vec![0.02]);
    }

    /// `OnContact` 0x00554280: a particle touching where it starts lands 0.01 above the touch below its centre, the
    /// touch's normal up.
    #[test]
    fn on_contact_a_start_touch_lands_off_the_touch_below_the_centre() {
        let at = landing(Vec3::new(1.0, 2.0, 3.0), Vec3::Z, 0.5);
        assert_eq!(at, on_contact(Vec3::new(1.0, 2.0, 2.5), Vec3::new(0.0, 0.0, -1.0)));
        assert!((at.z - 2.51).abs() < 1e-6, "{}", at.z);
        assert_eq!((at.x, at.y), (1.0, 2.0));
    }

    /// `OnContact` 0x00554280: a swept particle lands 0.01 off its touch point along the touch's outward normal.
    #[test]
    fn on_contact_a_swept_touch_lands_off_the_touch_along_its_normal() {
        let at = landing(Vec3::new(2.0, 0.0, 0.0), Vec3::X, 0.25);
        assert_eq!(at, on_contact(Vec3::new(1.75, 0.0, 0.0), Vec3::new(-1.0, 0.0, 0.0)));
        assert!((at.x - 1.76).abs() < 1e-6, "{}", at.x);
        assert_eq!((at.y, at.z), (0.0, 0.0));
    }

    /// Fixture: a sprite emitter of `orientation_behavior` whose spread turns every step (a delay far past any draw),
    /// spreads of 90 and 45 degrees.
    fn spreading(orientation_behavior: u32) -> Emitter {
        Emitter {
            orientation_behavior,
            movement_spread_x: 90.0,
            movement_spread_y: 45.0,
            inv_movement_spread_update_delay: 1000.0,
            ..sprite_emitter()
        }
    }

    /// Fixture: one step of `emitter` over `p`, and the velocity the spread gives about `first` then `second` on a fresh
    /// stream (the step's first draws are the spread's).
    fn spread_against(emitter: &Emitter, p: Particle, first: Vec3, second: Vec3) -> (Vec3, Vec3) {
        let sim = sprite_step(emitter, vec![p], STEP);
        let live = &sim.live;
        let expected = apply_movement_spread(
            p.velocity,
            first,
            second,
            live.movement_delay,
            live.movement_spread,
            STEP,
            &mut Lcg::default(),
        );
        (sim.particles[0].velocity, expected)
    }

    /// `ApplyMovementSpread` 0x0057C340 (0x0057C3A6-0x0057C3E0): the velocity turns about the particle's stored axes
    /// (+0x40, +0x50, +0x60, as its last orientation left them): for facings 0, 1 and 2 about A then B; for 3 and 4 about
    /// its normal then B; for any other about zero axes. The axes here are ones no facing gives, so only the stored ones
    /// can match.
    #[test]
    fn apply_movement_spread_turns_about_the_particles_axes_by_its_facing() {
        let mut p = sprite(0.01, 0.0, 0.0);
        p.velocity = Vec3::new(0.0, 0.0, 1.0);
        let (a, b, normal) = (
            Vec3::new(0.6, 0.8, 0.0),
            Vec3::new(0.0, 0.6, 0.8),
            Vec3::new(0.8, 0.0, 0.6),
        );
        p.axes = crate::rendering::particle_orientation::Axes { a, b, normal };
        for facing in [0, 1, 2] {
            let (got, expected) = spread_against(&spreading(facing), p, a, b);
            assert_eq!(got, expected, "facing {facing}");
        }
        for facing in [3, 4] {
            let (got, expected) = spread_against(&spreading(facing), p, normal, b);
            assert_eq!(got, expected, "facing {facing}");
        }
        // Any other facing: zero axes, the velocity scaled by the cosines.
        let (got, expected) = spread_against(&spreading(7), p, Vec3::ZERO, Vec3::ZERO);
        assert_eq!(got, expected);
        assert!(got.length() < 1.0);
    }

    /// `UpdateOrientation` 0x0057C7B0 calls the spread only for a spread other than 0 (no draw, no turn otherwise), and
    /// before the spin moves the angle: the axes are those of the angle the step starts with.
    #[test]
    fn update_orientation_spreads_only_with_a_spread_and_before_the_spin() {
        let mut p = sprite(0.01, 0.0, 0.0);
        p.velocity = Vec3::new(0.0, 0.0, 1.0);
        p.axes = crate::rendering::particle_orientation::WORLD_AXES;
        let still = Emitter {
            movement_spread_x: 0.0,
            movement_spread_y: 0.0,
            ..spreading(1)
        };
        let mut sim = EmitterSim::bare(&still);
        sim.particles = vec![p];
        let mut random = Lcg::default();
        let a = Default::default();
        step_emitter(
            &mut sim,
            &still,
            STEP,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert_eq!(sim.particles[0].velocity, p.velocity);
        assert_eq!(random.0, Lcg::default().0, "no draw");
        // Spinning: the turn is about the axes at the angle before this step's spin.
        p.spin = 0.25;
        let (got, expected) = spread_against(&spreading(1), p, Vec3::X, Vec3::Y);
        assert_eq!(got, expected);
    }

    /// Fixture: a ribbon emitter (`ObjectNodeEmitterSpriteLinked<SpriteParticle>`: linked, no mesh, no physics).
    fn ribbon_emitter() -> Emitter {
        Emitter {
            link_particles_together: true,
            ..sprite_emitter()
        }
    }

    /// The tags (inverse lives) of a step's particles, oldest first.
    fn tags_of(sim: &EmitterSim) -> Vec<f32> {
        sim.particles.iter().map(|p| p.inv_life).collect()
    }

    /// `UpdateParticles` 0x00584C20 (0x00584C48-0x00584C5D): an age of 0 or more, 0 included, grows by the step.
    #[test]
    fn ribbon_update_particles_ages_from_zero() {
        let sim = sprite_step(
            &ribbon_emitter(),
            vec![sprite(0.01, 0.0, 0.0), sprite(0.01, -0.0, 0.0), sprite(0.01, 0.5, 0.0)],
            0.25,
        );
        let ages: Vec<f32> = sim.particles.iter().map(|p| p.age).collect();
        assert_eq!(ages, vec![0.25, 0.25, 0.75]);
    }

    /// `UpdateParticles` 0x00584C20 (0x00584C60-0x00584C68): a negative age kills the particle, and the death takes
    /// every older one with it; the younger stay.
    #[test]
    fn ribbon_update_particles_removes_a_negative_age_and_the_older() {
        let sim = sprite_step(
            &ribbon_emitter(),
            vec![
                sprite(0.01, 0.0, 0.0),
                sprite(0.02, -1.0, 0.0),
                sprite(0.03, 0.0, 0.0),
                sprite(0.04, 0.0, 0.0),
            ],
            0.25,
        );
        assert_eq!(tags_of(&sim), vec![0.03, 0.04]);
    }

    /// `UpdateParticles` 0x00584C20 (0x00584C6A-0x00584C7B): age times inverse life at 1 or more kills; below 1, or a
    /// NaN product, lives; an inverse life of -1 never ages out.
    #[test]
    fn ribbon_update_particles_kills_at_the_end_of_life() {
        // 0.25 + 0.25 = 0.5 aged: x 2 is exactly 1 (dies).
        let sim = sprite_step(
            &ribbon_emitter(),
            vec![sprite(1.0, 0.25, 0.0), sprite(2.0, 0.25, 0.0), sprite(1.5, 0.25, 0.0)],
            0.25,
        );
        assert_eq!(tags_of(&sim), vec![1.5]);
        // x 1 is 0.5, x 1.9 is 0.95, x NaN, x -1: all live.
        let sim = sprite_step(
            &ribbon_emitter(),
            vec![
                sprite(1.0, 0.25, 0.0),
                sprite(1.9, 0.25, 0.0),
                sprite(f32::NAN, 0.25, 0.0),
                sprite(-1.0, 0.25, 0.0),
            ],
            0.25,
        );
        assert_eq!(sim.particles.len(), 4);
    }

    /// `UpdateParticles` 0x00584C20 (0x00584C54, 0x00584C68, 0x00584C7B): a NaN age neither grows nor kills, every test
    /// on it unordered.
    #[test]
    fn ribbon_update_particles_leaves_a_nan_age_alive() {
        let sim = sprite_step(
            &ribbon_emitter(),
            vec![sprite(0.01, f32::NAN, 0.0), sprite(0.02, 0.0, 0.0)],
            0.25,
        );
        assert_eq!(tags_of(&sim), vec![0.01, 0.02]);
        assert!(sim.particles[0].age.is_nan());
    }

    /// `UpdateParticles` 0x00584C20 (0x00584C7D-0x00584CAF): each death pops the head through the dying one, so two
    /// deaths take everything up to the younger, the living between them too.
    #[test]
    fn ribbon_update_particles_removes_through_the_youngest_death() {
        let sim = sprite_step(
            &ribbon_emitter(),
            vec![
                sprite(0.01, 0.0, 0.0),
                sprite(0.02, -1.0, 0.0),
                sprite(0.03, 0.0, 0.0),
                sprite(0.04, -1.0, 0.0),
                sprite(0.05, 0.0, 0.0),
            ],
            0.25,
        );
        assert_eq!(tags_of(&sim), vec![0.05]);
    }

    /// `UpdateParticles` 0x00584C20 (0x00584CCA-0x00584CDA): after a death the loop goes on, the younger aged and moved in
    /// the same step, once.
    #[test]
    fn ribbon_update_particles_ages_and_moves_the_younger_after_a_death() {
        let sim = sprite_step(
            &ribbon_emitter(),
            vec![sprite(0.01, -1.0, 1.0), sprite(0.02, 0.0, 1.0)],
            0.25,
        );
        assert_eq!(tags_of(&sim), vec![0.02]);
        assert_eq!(sim.particles[0].age, 0.25);
        assert!(
            (sim.particles[0].position.x - 0.25).abs() < 1e-6,
            "{}",
            sim.particles[0].position.x
        );
    }

    /// `UpdateParticles` 0x00584C20: a survivor is moved by `SpriteParticle::Update` 0x0057BF30 (0x00584CC5, its velocity
    /// times the step) and turned by `UpdateOrientation` 0x0057C7B0 (0x00584D18, its spin into its angle).
    #[test]
    fn ribbon_update_particles_runs_update_then_orientation() {
        let mut p = sprite(0.01, 0.0, 2.0);
        p.spin = 1.0;
        let sim = sprite_step(&ribbon_emitter(), vec![p], 0.25);
        let p = sim.particles[0];
        assert!((p.position.x - 0.5).abs() < 1e-6, "{}", p.position.x);
        assert!((p.angle - 0.25 * std::f32::consts::TAU).abs() < 1e-5, "{}", p.angle);
    }

    /// `UpdateParticles` 0x00584C20 (0x00584CE0-0x00584D2D): the orientation pass runs oldest first, so the movement
    /// spread's draws go to the particles in birth order, on one stream.
    #[test]
    fn ribbon_update_particles_spreads_in_birth_order() {
        let emitter = Emitter {
            link_particles_together: true,
            ..spreading(1)
        };
        let mut older = sprite(0.01, 0.0, 0.0);
        older.velocity = Vec3::new(0.0, 0.0, 1.0);
        older.axes = crate::rendering::particle_orientation::WORLD_AXES;
        let mut younger = older;
        younger.inv_life = 0.02;
        younger.velocity = Vec3::new(1.0, 0.0, 0.0);
        let sim = sprite_step(&emitter, vec![older, younger], STEP);
        let live = &sim.live;
        let mut random = Lcg::default();
        let expected: Vec<Vec3> = [older, younger]
            .iter()
            .map(|p| {
                apply_movement_spread(
                    p.velocity,
                    Vec3::X,
                    Vec3::Y,
                    live.movement_delay,
                    live.movement_spread,
                    STEP,
                    &mut random,
                )
            })
            .collect();
        let got: Vec<Vec3> = sim.particles.iter().map(|p| p.velocity).collect();
        assert_eq!(got, expected);
    }

    /// `UpdateParticles` 0x00584C20: the kill test (0x00584C60) comes before `SpriteParticle::Update` (0x00584CC5), so a
    /// joint Update ages to -1 on a target hit stays to the end of that step and goes at the next.
    #[test]
    fn ribbon_update_particles_removes_a_target_hit_at_the_next_step() {
        let emitter = Emitter {
            target_attraction: 1.0,
            target_radius: -1.0,
            kill_particle_when_target_hit: true,
            ..ribbon_emitter()
        };
        let mut sim = EmitterSim::bare(&emitter);
        let mut p = sprite(0.01, 0.0, -1.0);
        p.position = Vec3::new(0.05, 0.0, 0.0);
        sim.particles = vec![p];
        let a = Default::default();
        let mut random = Lcg::default();
        for _ in 0..2 {
            assert_eq!(sim.particles.len(), 1);
            step_emitter(
                &mut sim,
                &emitter,
                0.1,
                a,
                a,
                a.pose(),
                a.pose(),
                Quat::IDENTITY,
                Some(Vec3::ZERO),
                false,
                None,
                1.0,
                &mut random,
                &EYE,
            );
            if !sim.particles.is_empty() {
                assert_eq!(sim.particles[0].age, -1.0);
            }
        }
        assert!(sim.particles.is_empty());
    }

    /// `UpdateParticles` 0x00584C20 (0x00584C32, 0x00584CEC): with no joints nothing happens, no draw made.
    #[test]
    fn ribbon_update_particles_with_none_does_nothing() {
        let emitter = Emitter {
            link_particles_together: true,
            ..spreading(1)
        };
        let mut sim = EmitterSim::bare(&emitter);
        let mut random = Lcg::default();
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            STEP,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut random,
            &EYE,
        );
        assert!(sim.particles.is_empty());
        assert_eq!(random.0, Lcg::default().0, "no draw");
    }

    /// One live sprite moving up along z, spinning `spin`, its axes the world's x, y and z.
    fn spinner(spin: f32) -> Particle {
        Particle {
            position: Vec3::new(4.0, 2.0, 2.0),
            velocity: Vec3::Z,
            body: Vec3::Z,
            age: 0.0,
            inv_life: 0.1,
            size: 1.0,
            spin,
            angle: 0.0,
            frame: 0.0,
            axes: Axes {
                a: Vec3::new(1.0, 0.0, 0.0),
                b: Vec3::new(0.0, 1.0, 0.0),
                normal: Vec3::new(0.0, 0.0, 1.0),
            },
        }
    }

    /// One 0.1 s step of `emitter` (no births) over `p`: the particle after, and the stream.
    fn one_step(emitter: &Emitter, p: Particle) -> (Particle, Lcg) {
        let mut sim = EmitterSim::bare(emitter);
        sim.particles = vec![p];
        let a = Default::default();
        let eye = Eye {
            at: Vec3::new(1.0, -5.0, 2.0),
            forward: Vec3::new(0.0, 1.0, 0.0),
            up: Vec3::new(0.0, 0.0, 1.0),
            right: Vec3::new(1.0, 0.0, 0.0),
        };
        let mut random = Lcg::default();
        step_emitter(
            &mut sim,
            emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut random,
            &eye,
        );
        (sim.particles[0], random)
    }

    /// UpdateOrientation calls ApplyMovementSpread (0x0057C340) only with a spread in x or y (0x0057C7D6-0x0057C7E8):
    /// with both 0, however often the delay asks, nothing is drawn; with one, its draws are.
    #[test]
    fn the_movement_spread_runs_only_with_a_spread_in_x_or_y() {
        let mut emitter = Emitter {
            life: 10.0,
            inv_movement_spread_update_delay: 1000.0,
            ..Emitter::default()
        };
        let (p, random) = one_step(&emitter, spinner(0.0));
        assert_eq!(random.0, Lcg::default().0, "no draw");
        assert_eq!(p.velocity, Vec3::Z);
        emitter.movement_spread_y = 30.0;
        let (p, random) = one_step(&emitter, spinner(0.0));
        assert_ne!(random.0, Lcg::default().0, "the spread draws");
        assert_ne!(p.velocity, Vec3::Z);
    }

    /// The spread runs first (0x0057C7F2, before the facing at 0x0057C82D): facing 3's A is minus the velocity the spread
    /// has turned.
    #[test]
    fn the_spread_turns_the_velocity_before_facing_3_reads_it() {
        let emitter = Emitter {
            life: 10.0,
            orientation_behavior: 3,
            inv_movement_spread_update_delay: 1000.0,
            movement_spread_x: 60.0,
            movement_spread_y: 60.0,
            ..Emitter::default()
        };
        let (p, _) = one_step(&emitter, spinner(0.0));
        assert!(p.velocity.distance(Vec3::Z) > 1e-3, "turned: {:?}", p.velocity);
        let a = p.axes.a;
        assert!(
            a.distance(-p.velocity.normalized()) < 1e-5,
            "{a:?} against {:?}",
            p.velocity
        );
    }

    /// The spin grows by RotationalAcceleration * dt (0x0057C7FC-0x0057C80E), and the angle by 2 pi * the new spin * dt
    /// (0x0057C811-0x0057C82A), for every facing, one above 4 too, whose axes are left.
    #[test]
    fn the_spin_takes_its_acceleration_before_the_angle_grows() {
        for facing in [0, 2, 5] {
            let emitter = Emitter {
                life: 10.0,
                orientation_behavior: facing,
                rotational_acceleration: 2.0,
                ..Emitter::default()
            };
            let (p, _) = one_step(&emitter, spinner(1.0));
            assert!((p.spin - 1.2).abs() < 1e-6, "facing {facing}: {}", p.spin);
            assert!(
                (p.angle - 1.2 * 0.1 * std::f32::consts::TAU).abs() < 1e-5,
                "facing {facing}: {}",
                p.angle
            );
            if facing == 5 {
                assert_eq!(p.axes, spinner(1.0).axes);
            }
        }
        let still = Emitter {
            life: 10.0,
            ..Emitter::default()
        };
        let (p, _) = one_step(&still, spinner(1.0));
        assert_eq!(p.spin, 1.0, "no acceleration, no change");
    }

    /// The step's turn is 2 pi * spin * dt about the normal set at birth (0x0057C916): facing 2's A after one step lies
    /// that far round from +x.
    #[test]
    fn a_facing_2_sprite_turns_by_its_step_about_its_normal() {
        let emitter = Emitter {
            life: 10.0,
            orientation_behavior: 2,
            ..Emitter::default()
        };
        let (p, _) = one_step(&emitter, spinner(0.5));
        let turn = 0.5 * 0.1 * std::f32::consts::TAU;
        let a = p.axes.a;
        assert!(a.distance(Vec3::new(turn.cos(), turn.sin(), 0.0)) < 1e-5, "{a:?}");
        assert_eq!(p.axes.normal, Vec3::new(0.0, 0.0, 1.0));
    }

    /// A live mesh particle at `position` moving at `velocity`, aged `age`.
    fn mesh_particle(position: Vec3, velocity: Vec3, age: f32) -> Particle {
        Particle {
            position,
            velocity,
            body: velocity,
            age,
            inv_life: 0.1,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: Axes::default(),
        }
    }

    /// MeshParticle::Update 0x005AC618-0x005AC697: with inheritance the particle is first carried by the frame's move,
    /// p = R_now R_prev^-1 (p - prev) + now and v turned the same, then moved by the carried velocity.
    #[test]
    fn a_mesh_particle_is_carried_with_its_frame_before_it_moves() {
        let emitter = Emitter {
            life: 10.0,
            mesh_particle_model: "mesh".to_string(),
            particle_inheritance: 1,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![mesh_particle(Vec3::X, Vec3::X, 0.0)];
        let a = Default::default();
        let frame = from_rotation_translation(
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(5.0, 0.0, 0.0),
        );
        step_emitter(
            &mut sim,
            &emitter,
            0.5,
            a,
            a,
            a.pose(),
            frame,
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        let p = sim.particles[0];
        assert!(p.velocity.distance(Vec3::Y) < 1e-5, "{:?}", p.velocity);
        assert!(p.position.distance(Vec3::new(5.0, 1.5, 0.0)) < 1e-5, "{:?}", p.position);
    }

    /// MeshParticle::Update 0x005AC5FF-0x005AC612: no carry without inheritance, nor on a step of 1e-6 s or less; the
    /// particle still moves by its own velocity.
    #[test]
    fn a_mesh_particle_is_not_carried_without_inheritance_or_on_a_tiny_step() {
        let carried = |inheritance: u32, h: f32| {
            let emitter = Emitter {
                life: 10.0,
                mesh_particle_model: "mesh".to_string(),
                particle_inheritance: inheritance,
                ..Emitter::default()
            };
            let mut sim = EmitterSim::bare(&emitter);
            sim.particles = vec![mesh_particle(Vec3::X, Vec3::X, 0.0)];
            let a = Default::default();
            let frame = from_rotation_translation(
                Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                Vec3::new(5.0, 0.0, 0.0),
            );
            step_emitter(
                &mut sim,
                &emitter,
                h,
                a,
                a,
                a.pose(),
                frame,
                Quat::IDENTITY,
                None,
                false,
                None,
                1.0,
                &mut Lcg::default(),
                &Eye::default(),
            );
            sim.particles[0]
        };
        let p = carried(0, 0.5);
        assert_eq!(p.velocity, Vec3::X);
        assert!(p.position.distance(Vec3::new(1.5, 0.0, 0.0)) < 1e-5, "{:?}", p.position);
        let p = carried(1, crate::rendering::mesh_particle::MESH_PARTICLE_CARRY_STEP);
        assert_eq!(p.velocity, Vec3::X);
        assert!(p.position.distance(Vec3::X) < 1e-5, "{:?}", p.position);
    }

    /// SpriteParticle::Update 0x0057BF30's first test (0x0057BF42 to 0x0057BF55): a sprite is carried with its frame only
    /// with inheritance and on a step over 1e-6 s; at that step or without inheritance it keeps its own velocity.
    #[test]
    fn a_sprite_is_carried_with_its_frame_only_on_a_step_over_the_least() {
        let carried = |inheritance: u32, h: f32| {
            let emitter = Emitter {
                life: 10.0,
                particle_inheritance: inheritance,
                ..Emitter::default()
            };
            let mut sim = EmitterSim::bare(&emitter);
            sim.particles = vec![mesh_particle(Vec3::X, Vec3::X, 0.0)];
            let a = Default::default();
            let frame = from_rotation_translation(
                Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                Vec3::new(5.0, 0.0, 0.0),
            );
            step_emitter(
                &mut sim,
                &emitter,
                h,
                a,
                a,
                a.pose(),
                frame,
                Quat::IDENTITY,
                None,
                false,
                None,
                1.0,
                &mut Lcg::default(),
                &Eye::default(),
            );
            sim.particles[0]
        };
        let turned = carried(1, 0.5);
        assert!(
            turned.velocity.distance(Vec3::Y) < 1e-5,
            "carried: {:?}",
            turned.velocity
        );
        assert_eq!(carried(0, 0.5).velocity, Vec3::X, "no inheritance");
        assert_eq!(
            carried(1, SPRITE_CARRY_STEP).velocity,
            Vec3::X,
            "a step at the least is not over it"
        );
    }

    /// SpriteParticle::Update 0x0057BF5E-0x0057BFCB: the carried place is the position less the previous frame's place,
    /// turned by the previous orientation's conjugate (+0x80) and then by this one's (+0x70), plus this step's place
    /// (+0x50), with no scale; the update's motion follows with the turned velocity.
    #[test]
    fn sprite_particle_update_0x0057bf30_carries_the_place_with_the_frame() {
        let emitter = Emitter {
            life: 10.0,
            particle_inheritance: 1,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![mesh_particle(Vec3::new(3.0, 0.0, 0.0), Vec3::X, 0.0)];
        let a = Default::default();
        let previous = from_rotation_translation(Quat::IDENTITY, Vec3::new(2.0, 0.0, 0.0));
        let frame = from_rotation_translation(
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(5.0, 0.0, 0.0),
        );
        step_emitter(
            &mut sim,
            &emitter,
            0.5,
            a,
            a,
            previous,
            frame,
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        // (3 - 2) turned a quarter about z is (0, 1, 0), plus (5, 0, 0); then the turned velocity Y for 0.5 s.
        let p = sim.particles[0];
        assert!(p.position.distance(Vec3::new(5.0, 1.5, 0.0)) < 1e-5, "{:?}", p.position);
    }

    /// `sprite_particle_update` with no fall and no target unless given: (position, velocity, age).
    fn sprite_update(
        position: Vec3,
        velocity: Vec3,
        age: f32,
        acceleration: f32,
        world: Vec3,
        gravity: f32,
        target: Option<MeshParticleTarget>,
        dt: f32,
    ) -> (Vec3, Vec3, f32) {
        let (mut p, mut v, mut t) = (position, velocity, age);
        sprite_particle_update(&mut p, &mut v, &mut t, acceleration, world, gravity, target, dt);
        (p, v, t)
    }

    fn pull_target(position: Vec3, attraction: f32, radius: f32, kill_when_hit: bool) -> Option<MeshParticleTarget> {
        Some(MeshParticleTarget {
            position,
            attraction,
            radius,
            kill_when_hit,
        })
    }

    /// 0x0057BFCE-0x0057C096: the velocity becomes v + v (acceleration dt) + world acceleration dt.
    #[test]
    fn sprite_particle_update_0x0057bf30_accelerates_the_velocity() {
        let (_, v, _) = sprite_update(
            Vec3::ZERO,
            Vec3::new(1.0, 2.0, 0.0),
            0.0,
            0.5,
            Vec3::new(0.0, 0.0, 1.0),
            0.0,
            None,
            0.1,
        );
        assert!(v.distance(Vec3::new(1.05, 2.1, 0.1)) < 1e-6, "{v:?}");
    }

    /// 0x0057C078-0x0057C118: the position moves by (v' + (v a dt / 2 + world dt / 2) dt) dt.
    #[test]
    fn sprite_particle_update_0x0057bf30_moves_by_the_new_velocity_and_half_the_change() {
        // a dt = 1: v' = (2, 2, 0); the half change (0.5, 1, 0); (v' + half x 0.5) x 0.5 = (1.125, 1.25, 0).
        let (p, _, _) = sprite_update(
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::X,
            0.0,
            2.0,
            Vec3::new(0.0, 4.0, 0.0),
            0.0,
            None,
            0.5,
        );
        assert!(p.distance(Vec3::new(2.125, 1.25, 0.0)) < 1e-6, "{p:?}");
    }

    /// 0x0057C105-0x0057C150: z alone falls by (t^2 - (t - dt)^2) / 2 x -9.8 x gravity, t the age as given; the velocity
    /// takes none of it.
    #[test]
    fn sprite_particle_update_0x0057bf30_falls_in_z_by_the_age_and_not_the_velocity() {
        let (p, v, age) = sprite_update(Vec3::ZERO, Vec3::ZERO, 1.0, 0.0, Vec3::ZERO, 2.0, None, 0.5);
        let fall = ((1.0 - 0.25) * MESH_PARTICLE_HALF * MESH_PARTICLE_FALL * 2.0) as f32;
        assert_eq!(p, Vec3::new(0.0, 0.0, fall));
        assert!((fall + 7.35).abs() < 1e-5);
        assert_eq!(v, Vec3::ZERO);
        assert_eq!(age, 1.0);
    }

    /// 0x0057C153: with no target the update ends after the fall: no pull, and no hit however near.
    #[test]
    fn sprite_particle_update_0x0057bf30_without_a_target_neither_pulls_nor_kills() {
        let (p, _, age) = sprite_update(
            Vec3::ZERO,
            Vec3::new(-1.0, 0.0, 0.0),
            0.5,
            0.0,
            Vec3::ZERO,
            0.0,
            None,
            0.5,
        );
        assert_eq!(p, Vec3::new(-0.5, 0.0, 0.0));
        assert_eq!(age, 0.5);
    }

    /// 0x0057C193-0x0057C209: away from the target the pull runs along the line to it; on it (a squared distance under
    /// 1e-12) along the new velocity made unit.
    #[test]
    fn sprite_particle_update_0x0057bf30_pulls_along_the_line_or_on_the_target_the_velocity() {
        // Moved to (1, 0, 0); the target 3 off along y: pulled 0.5 along y, not along the velocity.
        let (p, _, _) = sprite_update(
            Vec3::ZERO,
            Vec3::new(2.0, 0.0, 0.0),
            0.0,
            0.0,
            Vec3::ZERO,
            0.0,
            pull_target(Vec3::new(1.0, 3.0, 0.0), 1.0, MESH_PARTICLE_EVERYWHERE, false),
            0.5,
        );
        assert!(p.distance(Vec3::new(1.0, 0.5, 0.0)) < 1e-6, "{p:?}");
        // Moved onto the target at (0, 0, 1): pulled 0.5 along the velocity.
        let (p, _, _) = sprite_update(
            Vec3::ZERO,
            Vec3::new(0.0, 0.0, 2.0),
            0.0,
            0.0,
            Vec3::ZERO,
            0.0,
            pull_target(Vec3::new(0.0, 0.0, 1.0), 1.0, MESH_PARTICLE_EVERYWHERE, false),
            0.5,
        );
        assert!(p.distance(Vec3::new(0.0, 0.0, 1.5)) < 1e-6, "{p:?}");
    }

    /// 0x0057C1C1-0x0057C1FA: radius -1 pulls by attraction x dt at any distance.
    #[test]
    fn sprite_particle_update_0x0057bf30_radius_minus_one_pulls_everywhere() {
        let (p, _, _) = sprite_update(
            Vec3::ZERO,
            Vec3::ZERO,
            0.0,
            0.0,
            Vec3::ZERO,
            0.0,
            pull_target(Vec3::new(1000.0, 0.0, 0.0), 2.0, MESH_PARTICLE_EVERYWHERE, false),
            0.5,
        );
        assert!(p.distance(Vec3::X) < 1e-6, "{p:?}");
    }

    /// 0x0057C232-0x0057C2D6: another radius pulls only inside it, by dt (1 - distance / radius) attraction; at it,
    /// beyond it, at radius 0 or a NaN radius, none.
    #[test]
    fn sprite_particle_update_0x0057bf30_pulls_inside_the_radius_with_a_falloff() {
        let at = |x: f32, radius: f32| {
            sprite_update(
                Vec3::ZERO,
                Vec3::ZERO,
                0.0,
                0.0,
                Vec3::ZERO,
                0.0,
                pull_target(Vec3::new(x, 0.0, 0.0), 2.0, radius, false),
                0.5,
            )
            .0
        };
        // 0.5 x (1 - 2/4) x 2 = 0.5.
        assert!(at(2.0, 4.0).distance(Vec3::new(0.5, 0.0, 0.0)) < 1e-6);
        assert_eq!(at(4.0, 4.0), Vec3::ZERO, "at the radius");
        assert_eq!(at(5.0, 4.0), Vec3::ZERO, "beyond it");
        assert_eq!(at(2.0, 0.0), Vec3::ZERO, "radius 0");
        assert_eq!(at(2.0, f32::NAN), Vec3::ZERO, "a NaN radius");
    }

    /// 0x0057C1D1: a negative attraction pushes the particle away from the target.
    #[test]
    fn sprite_particle_update_0x0057bf30_a_negative_attraction_repels() {
        let (p, _, _) = sprite_update(
            Vec3::ZERO,
            Vec3::ZERO,
            0.0,
            0.0,
            Vec3::ZERO,
            0.0,
            pull_target(Vec3::new(3.0, 0.0, 0.0), -2.0, MESH_PARTICLE_EVERYWHERE, false),
            0.5,
        );
        assert!(p.distance(Vec3::new(-1.0, 0.0, 0.0)) < 1e-6, "{p:?}");
    }

    /// 0x0057C2CB-0x0057C2D6: the pull moves the position alone; the velocity is the motion's.
    #[test]
    fn sprite_particle_update_0x0057bf30_the_pull_leaves_the_velocity() {
        let (p, v, _) = sprite_update(
            Vec3::ZERO,
            Vec3::Y,
            0.0,
            0.0,
            Vec3::ZERO,
            0.0,
            pull_target(Vec3::new(10.0, 0.0, 0.0), 2.0, MESH_PARTICLE_EVERYWHERE, false),
            0.5,
        );
        assert_eq!(v, Vec3::Y);
        assert!(p.x > 0.9, "{p:?}");
    }

    /// 0x0057C2D9-0x0057C31E: with the kill bit, a squared distance (before the pull) under |v'|^2 dt^2 ages the particle
    /// -1; v' is the velocity after the step's acceleration.
    #[test]
    fn sprite_particle_update_0x0057bf30_a_hit_ages_the_particle_minus_one() {
        let hit = |target_x: f32, attraction: f32, kill: bool, velocity: Vec3, world: Vec3| {
            sprite_update(
                Vec3::ZERO,
                velocity,
                0.5,
                0.0,
                world,
                0.0,
                pull_target(
                    Vec3::new(target_x, 0.0, 0.0),
                    attraction,
                    MESH_PARTICLE_EVERYWHERE,
                    kill,
                ),
                0.5,
            )
            .2
        };
        let back = Vec3::new(-1.0, 0.0, 0.0);
        // Moved to -0.5; the target 0.2 on: 0.04 < 1 x 0.25.
        assert_eq!(hit(-0.7, 0.0, true, back, Vec3::ZERO), MESH_PARTICLE_EVERYWHERE);
        assert_eq!(hit(-0.7, 0.0, false, back, Vec3::ZERO), 0.5, "no kill bit");
        // 1 m on: no hit, though the pull carries the particle onto the target.
        assert_eq!(hit(-1.5, 2.0, true, back, Vec3::ZERO), 0.5);
        // At rest, but accelerated to v' = (-2, 0, 0): moved to -1.25, the target 0.25 on: 0.0625 < 4 x 0.25.
        assert_eq!(
            hit(-1.5, 0.0, true, Vec3::ZERO, Vec3::new(-4.0, 0.0, 0.0)),
            MESH_PARTICLE_EVERYWHERE
        );
    }

    /// 0x0057C24E jumps to the hit test at 0x0057C2D9: a target whose radius does not reach the particle pulls none, and
    /// still kills on a hit.
    #[test]
    fn sprite_particle_update_0x0057bf30_a_hit_kills_outside_the_radius_too() {
        // Moved to (-0.5, 0, 0); the target 0.2 on, its radius 0.1: 0.04 < 1 x 0.25.
        let (p, _, age) = sprite_update(
            Vec3::ZERO,
            Vec3::new(-1.0, 0.0, 0.0),
            0.5,
            0.0,
            Vec3::ZERO,
            0.0,
            pull_target(Vec3::new(-0.7, 0.0, 0.0), 2.0, 0.1, true),
            0.5,
        );
        assert_eq!(p, Vec3::new(-0.5, 0.0, 0.0));
        assert_eq!(age, MESH_PARTICLE_EVERYWHERE);
    }

    /// BuildUpdateContext 0x0053EBC0: the context's inheritance byte (+0x40) is cleared with InheritVelocityInsteadOfPos
    /// (+0x331 bit 0x08, 0x0053EBF9-0x0053EC00) even with an inheritance: neither a sprite nor a mesh particle is carried.
    #[test]
    fn inherit_velocity_instead_of_pos_carries_no_particle() {
        let carried = |mesh: &str, instead: bool| {
            let emitter = Emitter {
                life: 10.0,
                mesh_particle_model: mesh.to_string(),
                particle_inheritance: 1,
                inherit_velocity_instead_of_pos: instead,
                ..Emitter::default()
            };
            let mut sim = EmitterSim::bare(&emitter);
            sim.particles = vec![mesh_particle(Vec3::X, Vec3::X, 0.0)];
            let a = Default::default();
            let frame = from_rotation_translation(
                Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
                Vec3::new(5.0, 0.0, 0.0),
            );
            step_emitter(
                &mut sim,
                &emitter,
                0.5,
                a,
                a,
                a.pose(),
                frame,
                Quat::IDENTITY,
                None,
                false,
                None,
                1.0,
                &mut Lcg::default(),
                &Eye::default(),
            );
            sim.particles[0].velocity
        };
        for mesh in ["", "mesh"] {
            assert!(carried(mesh, false).distance(Vec3::Y) < 1e-5, "{mesh:?} carried");
            assert_eq!(carried(mesh, true), Vec3::X, "{mesh:?} with the flag");
        }
    }

    /// BuildUpdateContext 0x0053EBC0 copies the node's place now (+0x470) and before (+0x480) and its orientation now
    /// (+0x4A0) and before (+0x4B0) into the context (0x0053EC06-0x0053EC6A): a carried sprite goes to
    /// R_now R_prev^-1 (p - prev) + now, its velocity turned the same, both frames counting.
    #[test]
    fn a_carried_sprite_goes_from_the_previous_frame_to_this_one() {
        let emitter = Emitter {
            life: 10.0,
            particle_inheritance: 1,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![mesh_particle(Vec3::new(1.0, 1.0, 0.0), Vec3::X, 0.0)];
        let a = Default::default();
        let previous = from_rotation_translation(
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            Vec3::new(1.0, 0.0, 0.0),
        );
        let frame = from_rotation_translation(Quat::from_rotation_z(std::f32::consts::PI), Vec3::new(0.0, 2.0, 0.0));
        step_emitter(
            &mut sim,
            &emitter,
            0.5,
            a,
            a,
            previous,
            frame,
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        let p = sim.particles[0];
        // Carried to (-1, 2, 0) with velocity +Y, then half a second along it.
        assert!(p.velocity.distance(Vec3::Y) < 1e-5, "{:?}", p.velocity);
        assert!(
            p.position.distance(Vec3::new(-1.0, 2.5, 0.0)) < 1e-5,
            "{:?}",
            p.position
        );
    }

    /// UpdateSpinAndMovementSpread 0x005ACCE0 calls ApplyMovementSpread only with a spread in x or y (0x005ACCF4-0x005ACD06):
    /// with both 0 a mesh particle draws nothing, however often the delay asks; with one, its draws are made.
    #[test]
    fn a_mesh_particle_spreads_only_with_a_spread_in_x_or_y() {
        let mut emitter = Emitter {
            life: 10.0,
            mesh_particle_model: "mesh".to_string(),
            inv_movement_spread_update_delay: 1000.0,
            ..Emitter::default()
        };
        let a = Default::default();
        let eye = Eye {
            forward: Vec3::new(0.0, 1.0, 0.0),
            ..Eye::default()
        };
        let run = |emitter: &Emitter| {
            let mut sim = EmitterSim::bare(emitter);
            sim.particles = vec![mesh_particle(Vec3::ZERO, Vec3::Z, 0.0)];
            let mut random = Lcg::default();
            step_emitter(
                &mut sim,
                emitter,
                0.1,
                a,
                a,
                a.pose(),
                a.pose(),
                Quat::IDENTITY,
                None,
                true,
                None,
                1.0,
                &mut random,
                &eye,
            );
            (sim.particles[0].velocity, random.0)
        };
        let (v, seed) = run(&emitter);
        assert_eq!(seed, Lcg::default().0, "no draw");
        assert_eq!(v, Vec3::Z);
        emitter.movement_spread_x = 30.0;
        let (v, seed) = run(&emitter);
        assert_ne!(seed, Lcg::default().0, "the spread draws");
        assert_ne!(v, Vec3::Z);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80 ages the particle before MeshParticle::Update, whose fall
    /// is between the new age less dt and the new age: from age 0, one 0.1 s step falls (0.01 - 0) / 2 x 9.8.
    #[test]
    fn a_mesh_particle_falls_from_its_aged_age() {
        let emitter = Emitter {
            life: 10.0,
            mesh_particle_model: "mesh".to_string(),
            gravity_multiplier: 1.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles = vec![mesh_particle(Vec3::ZERO, Vec3::ZERO, 0.0)];
        let a = Default::default();
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a.pose(),
            a.pose(),
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        let p = sim.particles[0];
        assert!((p.position.z + 0.049).abs() < 1e-6, "{}", p.position.z);
        assert_eq!(p.velocity, Vec3::ZERO);
    }
}
