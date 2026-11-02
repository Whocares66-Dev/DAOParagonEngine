//! A sound behind geometry (#371; DAOLib dev/AUDIO.md, Q5 "Occlusion", the manager's 0x005B7220 and 0x005B6EB0, and
//! `SoundOcclusionCache::Query` 0x00A2C700).
//!
//! FMOD's geometry is not used: the engine casts a ray from the listener to the event itself (`World::CollectRayHits`
//! 0x00648BD0 under mask 0x1024, every shape met) and folds the shapes' factors into a direct occlusion in 0 to 1,
//! which it smooths at 1.2 per second and hands to FMOD (`Event::set3DOcclusion`). The reverb occlusion it also hands
//! is never written, so it is always 0.
//!
//! FMOD turns the direct occlusion into a dry gain and, as the event system is started with software occlusion
//! (`EventSystem::init` flags 0x88 at 0x005C54B0; 0x08 read as `FMOD_INIT_SOFTWARE_OCCLUSION` from FMOD Ex's header by memory),
//! a low-pass. The curves are FMOD's and not reachable: the voice is given the gain 1 - occlusion and no filter
//! (INFERRED, #169), so it is louder and brighter behind a wall than the game's.
//!
//! Not ported, as the same output: the query's cache of eight rays (0x00A2C560..), which only spares casting a ray
//! already cast that frame.

use crate::audio::mixer::{Listener, Mixer, Spatial, spatial_gains};
use crate::movement::ground::Ground;
use crate::scripting::ScriptWorld;
use crate::world::level::Install;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_script::GameMode;

/// How fast the applied occlusion follows its target, per second (0x00AFEBC0; `sound_settings` row 2 says the same and is
/// not read).
const SPEED: f32 = 1.2;
/// Within this of the listener the occlusion is 0 (0x00AF70B0).
const NEAR: f32 = 0.05;
/// At its start a sound farther than this times its farthest distance is not tested (0x00AFEBD0).
const START_REACH: f32 = 1.25;
/// A static hit within this of an earlier one's `reach` is full occlusion (0x00AE7104).
const CLOSE: f32 = 0.5;

/// Whether an event of this category (lower case) is occludable: `Load` (0x005BAB98..0x005BABBC) clears the flag for the
/// conversation and narration voices, which are heard as spoken to the player.
pub fn occludable_category(category: &str) -> bool {
    !matches!(category, "voconversation" | "vonarration")
}

/// A shape the ray met, as `Query` kinds it from the shape's mask (bit 0x4 first, then 0x1000, then 0x20).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Occluder {
    /// A placeable, with its `placeable_types` `OcclusionFactor` (the object's +0x674; 0 for none).
    Placeable(f32),
    /// A tree (mask bit 0x1000) with its hit's edge angle in degrees (record +0x30).
    Tree { angle: f32 },
    /// The level's static geometry, with the length of the hit's position vector (INFERRED to be what the exe means by a
    /// distance: `Query` takes the square root of the squared position at hit +0x08..0x10, not of the offset from the
    /// ray's start, 0x00A2CA2E..).
    ///
    /// Its factor is the hit's edge angle over 45 (`RaycastReportAll::onHit` 0x00828400 writes it for a sphere, box and
    /// capsule; a box's is capped at 45), times the surface's `LowOcclusionFactor` x 0.01 (`sound_geometry_mat_types`
    /// row at hit +0x38) when that row is read (0x00A2CA7E..0x00A2CAB0).
    Static { reach: f32, angle: f32, low: Option<f32> },
    /// Any other shape.
    Other,
}

/// The direct occlusion of the shapes a ray met, in the order met: `occ + (1 - occ) f` for each shape's factor f,
/// stopping once it reaches 1. A static shape within half a metre of an earlier static one's reach is f = 1 (the exe's
/// own test, whatever its intent); else its factor is its edge angle over 45, scaled by the surface's row.
pub fn direct_occlusion(hits: &[Occluder]) -> f32 {
    let mut occlusion = 0.0f32;
    let mut reaches: Vec<f32> = Vec::new();
    for hit in hits {
        let f = match *hit {
            Occluder::Placeable(f) => f,
            Occluder::Tree { angle } => angle / 45.0,
            Occluder::Static { reach, angle, low } => {
                let near = reaches.iter().any(|r| (reach - r).abs() < CLOSE);
                reaches.push(reach);
                if near {
                    1.0
                } else {
                    low.map_or(angle / 45.0, |low| low * 0.01 * (angle / 45.0))
                }
            }
            Occluder::Other => 0.0,
        };
        occlusion += (1.0 - occlusion) * f;
        if occlusion >= 1.0 {
            return 1.0;
        }
    }
    occlusion
}

/// One sound's occlusion: the target the last test gave and the value applied (the instance's +0x24 and +0x2C).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OcclusionState {
    target: f32,
    applied: f32,
    /// The next test snaps instead of gliding: set at the start and after a test was skipped (+0xC1).
    snap: bool,
    /// No frame has run yet: the sound is at its start (0x005BAC80's test, which has a reach limit).
    fresh: bool,
}

impl Default for OcclusionState {
    fn default() -> Self {
        Self {
            target: 0.0,
            applied: 0.0,
            snap: true,
            fresh: true,
        }
    }
}

impl OcclusionState {
    /// The occlusion applied to the voice.
    pub fn applied(&self) -> f32 {
        self.applied
    }

    /// Whether the sound is cast for this frame (0x005B7220), given its distance from the listener, the farthest it is
    /// heard from and whether it is audible: `Some(true)` to cast, `Some(false)` for the near case (occlusion 0 with no
    /// ray), `None` to leave the target as it was.
    pub fn wants_cast(&mut self, distance: f32, max: f32, audible: bool) -> Option<bool> {
        if self.fresh && distance > START_REACH * max {
            self.snap = true;
            return None;
        }
        if distance < NEAR {
            return Some(false);
        }
        // An inaudible sound is not cast for unless it is fully occluded (to be able to come out of it), and its next test
        // snaps.
        if !audible && self.target != 1.0 {
            self.snap = true;
            return None;
        }
        Some(true)
    }

    /// One frame (0x005B6EB0): a test's `direct` becomes the target, then the applied value moves toward it by
    /// `SPEED * dt` without overshooting, or onto it at once for the first test after a start or a skipped one.
    pub fn frame(&mut self, direct: Option<f32>, dt: f32) {
        self.fresh = false;
        let mut snap = false;
        if let Some(direct) = direct {
            self.target = direct;
            snap = std::mem::take(&mut self.snap);
        }
        if snap {
            self.applied = self.target;
        } else {
            let step = SPEED * dt;
            self.applied = if self.applied < self.target {
                (self.applied + step).min(self.target)
            } else {
                (self.applied - step).max(self.target)
            };
        }
    }
}

pub struct OcclusionPlugin;

impl Plugin for OcclusionPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, occlude.before(crate::audio::mixer::DriveSet));
    }
}

/// A placeable's `OcclusionFactor`, none for an appearance without the column.
fn placeable_factor(install: &daolib_sys::Index, factors: &mut HashMap<i32, f32>, appearance: i32) -> f32 {
    *factors.entry(appearance).or_insert_with(|| {
        install
            .table_number("placeable_types.gda", appearance, "OcclusionFactor")
            .map_or(0.0, |f| f as f32)
    })
}

/// A surface's `LowOcclusionFactor` (`sound_geometry_mat_types`, table 156, hash 0xAE2B65F5), none where its row is not read.
fn surface_factor(install: &daolib_sys::Index, rows: &mut HashMap<i32, Option<f32>>, row: i32) -> Option<f32> {
    *rows.entry(row).or_insert_with(|| {
        install
            .table_number("sound_geometry_mat_types.gda", row, "LowOcclusionFactor")
            .ok()
            .map(|f| f as f32)
    })
}

/// Tests every occludable sound against the listener and moves its occlusion (the manager's per-frame pass, 0x005BD880).
///
/// A sound is tested when its voice is spatial and its event says `Occludable` (a sound object's field; every other event
/// but the conversation and narration voices, which `Load` 0x005BAB98 clears), and the mode is not the party picker's.
/// `DisableSoundOcclusion` (the manager's +0x55) is not an option of Paragon's, so occlusion is on.
fn occlude(
    time: Res<Time<Real>>,
    listener: Res<Listener>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    ground: Option<Res<Ground>>,
    mut mixer: ResMut<Mixer>,
    mut factors: Local<HashMap<i32, f32>>,
    mut surfaces: Local<HashMap<i32, Option<f32>>>,
) {
    let _phase = daolib_sys::profile::phase("sys occlusion::occlude");
    if !listener.placed {
        return;
    }
    let dt = time.delta_secs();
    let tests = world.0.interface.game_mode != GameMode::PartyPicker;
    let from = listener.at.to_array();
    mixer.each_spatial(|spec: &Spatial, state: &mut OcclusionState| {
        let mut direct = None;
        if tests && spec.occludable {
            let distance = spec.at.distance(listener.at);
            // FMOD's audibility also counts volume and occlusion; distance alone stands in (INFERRED, #169).
            let (left, right, _) = spatial_gains(&listener, spec);
            match state.wants_cast(distance, spec.max, left + right > 0.0) {
                Some(true) => {
                    let hits = ground
                        .as_ref()
                        .map_or_else(Vec::new, |g| g.sound_ray(from, spec.at.to_array()));
                    let kinds: Vec<Occluder> = hits
                        .iter()
                        .map(|(hit, owner)| match hit.bits0 {
                            b if b & 0x4 != 0 => Occluder::Placeable(
                                owner
                                    .and_then(|o| world.0.get(o))
                                    .map_or(0.0, |o| placeable_factor(&install.0, &mut factors, o.appearance)),
                            ),
                            b if b & 0x1000 != 0 => Occluder::Tree { angle: hit.edge_angle },
                            b if b & 0x20 != 0 => Occluder::Static {
                                reach: Vec3::from_array(hit.point).length(),
                                angle: hit.edge_angle,
                                low: surface_factor(&install.0, &mut surfaces, hit.sound),
                            },
                            _ => Occluder::Other,
                        })
                        .collect();
                    direct = Some(direct_occlusion(&kinds));
                }
                Some(false) => direct = Some(0.0),
                None => {}
            }
        }
        state.frame(direct, dt);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_fold_as_one_minus_the_product_of_what_is_left() {
        assert_eq!(direct_occlusion(&[]), 0.0);
        let two = direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Placeable(0.5)]);
        assert!((two - 0.75).abs() < 1e-6);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(1.0), Occluder::Placeable(0.5)]),
            1.0
        );
    }

    #[test]
    fn a_wall_occludes_by_its_edge_angle_over_45_and_its_surface() {
        let wall = |reach, angle, low| Occluder::Static { reach, angle, low };
        assert_eq!(direct_occlusion(&[wall(10.0, 22.5, None)]), 0.5);
        // Stone's row is 100 per cent, wood's 40.
        assert!((direct_occlusion(&[wall(10.0, 45.0, Some(40.0))]) - 0.4).abs() < 1e-6);
        assert_eq!(direct_occlusion(&[Occluder::Tree { angle: 45.0 }]), 1.0);
        // The test is on the length of the hit's position, not on the ray: reaches 0.3 apart are full occlusion.
        assert_eq!(direct_occlusion(&[wall(10.0, 0.0, None), wall(10.3, 0.0, None)]), 1.0);
        assert_eq!(direct_occlusion(&[wall(10.0, 0.0, None), wall(14.0, 0.0, None)]), 0.0);
        assert_eq!(direct_occlusion(&[Occluder::Other]), 0.0);
    }

    #[test]
    fn the_applied_value_glides_at_1_2_a_second_and_the_first_test_snaps() {
        let mut s = OcclusionState::default();
        s.frame(Some(0.8), 0.1);
        assert_eq!(s.applied(), 0.8, "the start snaps");
        s.frame(Some(0.0), 0.25);
        assert!((s.applied() - 0.5).abs() < 1e-6);
        s.frame(None, 1.0);
        assert_eq!(s.applied(), 0.0, "no overshoot");
    }

    #[test]
    fn a_sound_is_cast_for_unless_far_at_its_start_near_or_inaudible() {
        let mut s = OcclusionState::default();
        assert_eq!(s.wants_cast(30.0, 20.0, true), None);
        s.frame(None, 0.0);
        assert_eq!(s.wants_cast(30.0, 20.0, true), Some(true));
        assert_eq!(s.wants_cast(0.04, 20.0, true), Some(false));
        s.frame(Some(0.3), 0.0);
        assert_eq!(s.wants_cast(5.0, 20.0, false), None);
        // The next test then snaps.
        s.frame(Some(0.6), 0.01);
        assert_eq!(s.applied(), 0.6);
        // Fully occluded and inaudible is still cast, so it can come out.
        s.frame(Some(1.0), 0.0);
        assert_eq!(s.wants_cast(5.0, 20.0, false), Some(true));
    }
}
