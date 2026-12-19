//! One step of an emitter (the kinds' `UpdateParticles` 0x005528E0, 0x005523E0, 0x00584C20 and 0x00584FC0, then the
//! births of `Update` 0x00552CF0 and 0x00583F80), in the exe's order:
//!
//! 1. Its splats age (`UpdateSplats` 0x005411B0); one a particle leaves this step is not aged in it.
//! 2. Its living particles, by its kind: each aged; one dead (past its life, or marked) goes, in a sprite or mesh
//!    emitter the last particle taking its slot, in a ribbon every older one with it; the rest moved and turned
//!    (`move_particle`) and their flipbooks advanced. A physics particle that lands leaves a splat and goes.
//! 3. Without its Object's emit bit, a sprite emitter stops here and its carry restarts.
//! 4. The births: the count ([`compute_spawn_count`](super::spawn_count::compute_spawn_count)), read unsigned as the
//!    exe's loops read it; each placed on the node's path since the last update (evenly for a per-metre ribbon), or on
//!    the bound shapes by their share of volume, and made by [`birth`](super::birth::birth); a full emitter (256
//!    particles, a ribbon 255) bears no more.

mod bear;
mod motion;

#[cfg(test)]
mod advance_tests;
#[cfg(test)]
mod bear_tests;
#[cfg(test)]
mod lifecycle_tests;
#[cfg(test)]
mod mesh_tests;
#[cfg(test)]
mod physics_tests;
#[cfg(test)]
mod ribbon_tests;
#[cfg(test)]
mod sprite_tests;
#[cfg(test)]
mod test_support;

use super::blueprint::{Emitter, NodeKind};
use super::sim::{EmitterSim, Frame, Lcg, NodeFrame, ParticleScene, Pose, Ribbon};
use super::splats::{spawn_splat, update_splats};
use motion::{Landed, Motion, step_living, step_ribbon};

/// One step's time and frames: `before` and `carrier_before` where the node and its carrying frame were at the start of
/// the step, the frame's now.
pub(super) struct Step<'a> {
    pub dt: f32,
    /// The time the physics scene stepped by in this step ([`Frame::physics_seconds`]; none in a presimulation).
    pub physics: f32,
    pub before: NodeFrame,
    pub carrier_before: Pose,
    pub frame: &'a Frame,
    /// Whether this step reaches the births.
    pub emit: bool,
}

impl EmitterSim {
    /// One step of `step.dt` seconds; `updated`, where given, is a mesh emitter's count of particles its call updates
    /// (read once before a presimulation's steps, 0x005841D8, less one for each death).
    pub(super) fn step(
        &mut self,
        emitter: &Emitter,
        step: &Step,
        scene: Option<&dyn ParticleScene>,
        random: &mut Lcg,
        updated: Option<&mut usize>,
    ) {
        if self.kind == NodeKind::Ribbon && self.ribbon.is_none() {
            self.ribbon = Some(Ribbon {
                frame: if emitter.flipbook_random_start_frame {
                    random.unit()
                } else {
                    0.0
                },
                uv_count: -1,
            });
        }
        // Linked sprite emitters (`ObjectNodeEmitterSpriteLinked::UpdateParticles` 0x00584C20, 0x00584FC0) never
        // spawn splats and keep landed physics joints alive in place.
        let splat = emitter
            .splat
            .as_ref()
            .filter(|s| s.width > 0.0 && self.kind != NodeKind::Ribbon);
        if let Some(splat) = splat {
            update_splats(&mut self.splats, splat, step.dt);
        }
        let motion = Motion::of(self.kind, self.tangents, emitter, &self.live, step);
        if self.kind == NodeKind::Ribbon {
            step_ribbon(&mut self.particles, emitter, &self.live, &motion, step, scene, random);
        } else {
            let mut landed = splat.map(|_| Landed::new());
            step_living(
                &mut self.particles,
                emitter,
                &self.live,
                &motion,
                step,
                scene,
                random,
                updated,
                landed.as_mut(),
            );
            if let (Some(splat), Some(landed)) = (splat, landed) {
                for at in landed.iter() {
                    let laid = self.splats.len();
                    spawn_splat(&mut self.splats, splat, at, scene, random);
                    if let Some(record) = self.splats.get(laid) {
                        self.bounds.splat_spawned(record.vertices.iter().map(|&(p, _)| p));
                    }
                }
            }
        }
        if !step.emit {
            // The emit bit clear: no count, so a burst stays armed, and the carry restarts (0x0055348D).
            self.carry = 0.0;
            return;
        }
        bear::bear(
            self.kind,
            emitter,
            &self.live,
            &mut self.particles,
            &mut self.carry,
            &mut self.armed,
            &mut self.ribbon,
            &self.shapes,
            &mut self.shares,
            step,
            random,
        );
    }
}
