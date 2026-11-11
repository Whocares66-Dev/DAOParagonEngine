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
//! The query's cache of eight rays is not kept: the sound manager's update empties it each pass (`Invalidate` 0x00A2C560), so it only spares casting a
//! ray already cast in the pass, and the answer is the same (a `left` row of dev/ledger_notes.csv, 0x00A2C7A4).

use crate::audio::mixer::{Listener, Mixer, Spatial};
use crate::movement::ground::RayScene;
use crate::scripting::ScriptWorld;
use crate::world::level::Install;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::GameMode;

/// How fast the applied occlusion follows its target, per second (the double at 0x00AFEBC0; `sound_settings` row 2 says the
/// same and the loader skips it).
const SPEED: f64 = 1.2;
/// At its start a sound farther than this times its farthest distance is not tested (the double at 0x00AFEBD0).
const START_REACH: f64 = 1.25;
/// The modulus of the roll, `rand() % 100` (0x005B7378).
const ROLL_MODULUS: i32 = 0x64;
/// `TestOcclusion::s_testPercent` (0x00BF981C holds 100): a roll of `rand() % 100` above it is not cast for.
const TEST_PERCENT: i32 = 100;
/// Within this of the listener the occlusion is 0 (0x00AF70B0).
const NEAR: f32 = 0.05;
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

/// What `SoundManager::TestOcclusion` (0x005B7220) decided for a sound this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing is changed (a gate, the reach at the start, an inaudible sound, the roll).
    Return,
    /// The ray is of no length: both occlusions are 0 with no ray cast (0x005B7370).
    Clear,
    /// The ray is cast through `SoundOcclusionCache::Query` (0x00A2C700).
    Query,
}

/// What the test reads of a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TestInputs {
    /// How far the sound is from the listener for the start's reach test: its position itself when it is head-relative.
    pub start_distance: f32,
    /// The instance's max distance (+0x10).
    pub max: f32,
    /// The event's audibility (`GetInfo`'s first output, 0x005B72F9).
    pub audibility: f32,
    /// The direct occlusion FMOD holds for the event now (`GetOcclusion`, 0x005B7306).
    pub occlusion: f32,
    /// The length of the ray from the listener to the sound's position (0x005B7370).
    pub ray_length: f32,
    /// The roll `rand() % 100` (0x005B7385).
    pub roll: i32,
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

    /// Whether this is the sound's first test, taken as it starts; asking ends it (the exe's start call, 0x005BAC80, is the
    /// one with `atStart` set).
    pub fn take_start(&mut self) -> bool {
        std::mem::take(&mut self.fresh)
    }

    /// `SoundManager::TestOcclusion` (0x005B7220) past its gates (the manager's occlusion switch, the instance's occludable
    /// byte, the mode, the instance being 3-D: the caller's). At its start a sound beyond 1.25 times its max distance is not
    /// tested (0x005B72BF, the double at 0x00AFEBD0). Later one the event reports inaudible, whose occlusion is not 1.0,
    /// is not tested and snaps at its next test (0x005B730A, 0x005B72F9, 0x005B7306); at its start it is. A ray of no
    /// length (0.05 or less, 0x005B7370) gives occlusion 0; else the roll against `s_testPercent` (0x005B7385) lets the
    /// ray be cast or not.
    pub fn test_occlusion(&mut self, at_start: bool, i: &TestInputs) -> Verdict {
        if at_start && f64::from(i.max) * START_REACH < f64::from(i.start_distance) {
            return Verdict::Return;
        }
        if i.audibility <= 0.0 && i.occlusion != 1.0 && !at_start {
            self.snap = true;
            return Verdict::Return;
        }
        if f64::from(i.ray_length) <= f64::from(NEAR) {
            Verdict::Clear
        } else if TEST_PERCENT < i.roll {
            Verdict::Return
        } else {
            Verdict::Query
        }
    }

    /// The end of a test that gave a direct occlusion (0x005B73C7): it is the target; when the snap is set the applied value
    /// goes onto it (`SmoothOcclusion(-1.0)`, 0x00AE2E00) and the flag is cleared.
    pub fn store(&mut self, direct: f32) {
        self.target = direct;
        if self.snap {
            self.smooth_occlusion(-1.0);
            self.snap = false;
        }
    }

    /// `SoundEventInstance::SmoothOcclusion` (0x005B6EB0), run for every instance each frame before its test. The applied value
    /// (+0x2C) equal to the target (+0x24) returns at once (0x005B6EBD, `JNP` to the `RET` at 0x005B6F53, past everything
    /// below). Otherwise: with `dt` above 0 (0x005B6ED2: `dt` of 0 or less, or not a number, jumps to the snap) it moves toward
    /// the target by `dt` x 1.2 per second (0x00AFEBC0) and stays there unless it passed it (0x005B6F05, 0x005B6F27); else it
    /// is the target (0x005B6F2D). Then the reverb part (0x005B6F33: +0x30 = +0x28, `SetOcclusion`) runs; the reverb
    /// occlusion is 0 on every path that writes it (0x005B7370, `Query`'s flag), so it has nothing to apply here and the
    /// voice takes the direct value alone.
    pub fn smooth_occlusion(&mut self, dt: f32) {
        if self.applied == self.target {
            return;
        }
        if 0.0 < dt {
            let step = f64::from(dt) * SPEED;
            if self.applied <= self.target {
                self.applied = (step + f64::from(self.applied)) as f32;
                if self.applied <= self.target {
                    return;
                }
            } else {
                self.applied = (f64::from(self.applied) - step) as f32;
                if self.target <= self.applied {
                    return;
                }
            }
        }
        self.applied = self.target;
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

/// The gates of `SoundManager::TestOcclusion` (0x005B7220), each a return that leaves the instance alone: the manager's
/// occlusion switch (+0x55, 0x005B7235), the instance's occludable byte (+0xBD, 0x005B7242), the mode not being the party
/// picker's (0x005B724C: 0xC) and the instance being 3-D (+0x18 equal to 1, 0x005B7256).
fn passes_gates(enabled: bool, occludable: bool, mode: GameMode, spatial: bool) -> bool {
    enabled && occludable && mode != GameMode::PartyPicker && spatial
}

/// The ends of the ray `SoundOcclusionCache::Query` casts: from its first argument, the sound's position, to its second, the
/// listener's (0x00A2C852: `World::CollectRayHits` from = the sound, to = the listener; the caller 0x005B7220 passes them so).
fn ray_ends(sound: Vec3, listener: Vec3) -> ([f32; 3], [f32; 3]) {
    (sound.to_array(), listener.to_array())
}

/// Tests every occludable sound against the listener and moves its occlusion (the manager's per-frame pass, 0x005BD880: each
/// live instance is smoothed, 0x005B6EB0, then tested, 0x005B7220).
///
/// A sound is tested when its voice is spatial and its event says `Occludable` (a sound object's field; every other event
/// but the conversation and narration voices, which `Load` 0x005BAB98 clears), and the mode is not the party picker's (0x005B724C).
/// `DisableSoundOcclusion` (the manager's +0x55) is not an option of Paragon's, so occlusion is on.
///
/// The ray runs from the sound to the listener, as `Query` is called (0x00A2C852: from = the sound's position).
///
/// The event's audibility (`Event::getInfo`) is FMOD's closed and not reachable: this mixer's is the voice's volume, fade and
/// category gain times its rolloff at the distance times what the occlusion lets through, 0 once it is beyond its reach or fully
/// occluded. That is this mixer's design, not the exe's.
fn occlude(
    time: Res<Time<Real>>,
    listener: Res<Listener>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    volumes: Res<crate::audio::mixer::Volumes>,
    ground: RayScene,
    mut mixer: ResMut<Mixer>,
    mut factors: Local<HashMap<i32, f32>>,
    mut surfaces: Local<HashMap<i32, Option<f32>>>,
) {
    let _phase = daolib_sys::profile::phase("sys occlusion::occlude");
    if !listener.placed {
        return;
    }
    let dt = time.delta_secs();
    let mode = world.0.interface.game_mode;
    mixer.each_spatial(&volumes, |spec: &Spatial, state: &mut OcclusionState, gain: f32| {
        state.smooth_occlusion(dt);
        let at_start = state.take_start();
        // DisableSoundOcclusion is no option of Paragon's: the manager's switch is on. The voice is spatial.
        if !passes_gates(true, spec.occludable, mode, true) {
            return;
        }
        let offset = spec.offset(&listener);
        let inputs = TestInputs {
            start_distance: offset.length(),
            max: spec.max,
            audibility: crate::audio::mixer::audibility(spec, &listener, gain, state.applied()),
            occlusion: state.applied(),
            ray_length: spec.at.distance(listener.at),
            // `rand() % 100` (0x005B7378, 0x005B737D), the draw spread over 0 to the modulus.
            roll: (crate::audio::soundbank::rand() * ROLL_MODULUS as f32) as i32,
        };
        let direct = match state.test_occlusion(at_start, &inputs) {
            Verdict::Return => return,
            Verdict::Clear => 0.0,
            Verdict::Query => {
                let (from, to) = ray_ends(spec.at, listener.at);
                let hits = ground.get().map_or_else(Vec::new, |g| g.sound_ray(from, to));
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
                direct_occlusion(&kinds)
            }
        };
        state.store(direct);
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

    fn inputs() -> TestInputs {
        TestInputs {
            start_distance: 10.0,
            max: 20.0,
            audibility: 1.0,
            occlusion: 0.0,
            ray_length: 10.0,
            roll: 0,
        }
    }

    // 0x005B6EB0 SmoothOcclusion: 0x005B6EBD nothing at the target (it returns before the reverb part); 0x005B6ED2 dt not above 0
    // snaps; 0x005B6EE1 which way; the step 1.2 a second (0x00AFEBC0); 0x005B6F05 and 0x005B6F27 stay where it stopped short;
    // 0x005B6F33 the reverb part, whose value is always 0.
    #[test]
    fn the_applied_value_glides_at_1_2_a_second_without_overshoot_and_snaps_for_no_time() {
        let mut s = OcclusionState::default();
        s.store(0.8);
        assert_eq!(s.applied(), 0.8, "the first test snaps");
        s.store(0.0);
        assert_eq!(s.applied(), 0.8, "a test after it only sets the target");
        s.smooth_occlusion(0.25);
        assert!((s.applied() - 0.5).abs() < 1e-6);
        s.smooth_occlusion(1.0);
        assert_eq!(s.applied(), 0.0, "no overshoot");
        s.smooth_occlusion(1.0);
        assert_eq!(s.applied(), 0.0, "at the target nothing moves");
        s.store(1.0);
        s.smooth_occlusion(0.25);
        assert!((s.applied() - 0.3).abs() < 1e-6, "rising");
        s.smooth_occlusion(0.0);
        assert_eq!(s.applied(), 1.0, "no time snaps");
    }

    // 0x005B7261 and 0x005B72BF: the start's reach test, 1.25 times the max distance, the double at 0x00AFEBD0.
    #[test]
    fn at_its_start_a_sound_beyond_1_25_times_its_max_distance_is_not_tested() {
        let mut s = OcclusionState::default();
        let far = TestInputs {
            start_distance: 25.5,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(true, &far), Verdict::Return);
        let edge = TestInputs {
            start_distance: 25.0,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(true, &edge), Verdict::Query);
        // Later frames have no reach test (0x005B7261: not at the start goes on).
        assert_eq!(s.test_occlusion(false, &far), Verdict::Query);
    }

    // 0x005B72F9, 0x005B7306 and 0x005B730A: an inaudible sound is not tested later unless fully occluded, and then it snaps;
    // at its start it is tested all the same.
    #[test]
    fn an_inaudible_sound_is_tested_at_its_start_and_later_only_when_fully_occluded() {
        let mut s = OcclusionState::default();
        s.store(0.4);
        let quiet = TestInputs {
            audibility: 0.0,
            ..inputs()
        };
        assert_eq!(
            s.test_occlusion(true, &quiet),
            Verdict::Query,
            "0x005B730A: at the start it goes on"
        );
        assert_eq!(s.test_occlusion(false, &quiet), Verdict::Return);
        // The snap flag is set, so the next test's answer lands at once.
        s.store(0.9);
        assert_eq!(s.applied(), 0.9);
        // 0x005B7306: the occlusion FMOD holds is what is compared, and at 1.0 the sound is tested to come out.
        let shut = TestInputs {
            occlusion: 1.0,
            ..quiet
        };
        assert_eq!(s.test_occlusion(false, &shut), Verdict::Query);
        // 0x005B72F9: an audible one is tested.
        assert_eq!(s.test_occlusion(false, &inputs()), Verdict::Query);
        // The stored target is not what is compared: a target of 1.0 with the applied value below it is still skipped.
        let mut t = OcclusionState::default();
        t.store(0.2);
        t.store(1.0);
        let gliding = TestInputs {
            audibility: 0.0,
            occlusion: t.applied(),
            ..inputs()
        };
        assert_eq!(t.test_occlusion(false, &gliding), Verdict::Return);
    }

    // 0x005B7370 and 0x005B7385: a ray of 0.05 or less is occlusion 0 with no cast; else the roll against s_testPercent
    // (0x00BF981C, 100) lets it be cast.
    #[test]
    fn a_ray_of_no_length_clears_and_the_roll_decides_the_cast() {
        let mut s = OcclusionState::default();
        let near = TestInputs {
            ray_length: 0.05,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(false, &near), Verdict::Clear);
        let past = TestInputs {
            ray_length: 0.051,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(false, &past), Verdict::Query);
        let rolled_99 = TestInputs { roll: 99, ..inputs() };
        assert_eq!(s.test_occlusion(false, &rolled_99), Verdict::Query);
        let over = TestInputs { roll: 101, ..inputs() };
        assert_eq!(
            s.test_occlusion(false, &over),
            Verdict::Return,
            "a roll above s_testPercent is not cast for"
        );
    }

    // 0x005B73C7: the snap flag is read when the result is stored, and cleared.
    #[test]
    fn the_snap_flag_is_cleared_once_a_result_lands() {
        let mut s = OcclusionState::default();
        s.store(0.5);
        assert_eq!(s.applied(), 0.5);
        s.store(0.0);
        assert_eq!(
            s.applied(),
            0.5,
            "0x005B73C7: the flag is clear, the result only becomes the target"
        );
        assert!(s.take_start());
        assert!(!s.take_start(), "the start is taken once");
    }

    // 0x005B7235, 0x005B7242, 0x005B724C, 0x005B7256: the gates, each a return that touches nothing.
    #[test]
    fn the_four_gates_each_leave_the_sound_alone() {
        assert!(passes_gates(true, true, GameMode::Explore, true));
        assert!(!passes_gates(false, true, GameMode::Explore, true), "0x005B7235");
        assert!(!passes_gates(true, false, GameMode::Explore, true), "0x005B7242");
        assert!(!passes_gates(true, true, GameMode::PartyPicker, true), "0x005B724C");
        assert!(!passes_gates(true, true, GameMode::Explore, false), "0x005B7256");
    }

    // SoundOcclusionCache::Query 0x00A2C700, the fold of what the ray met. 0x00A2C74E and 0x00A2C773: with no area there is no
    // ray and the occlusion is 0 (an empty list here); 0x00A2C863 and 0x00A2C898: no hits, 0; 0x00A2C8BA and 0x00A2C8C6 are the
    // hit vector's bounds (Rust's slices). The cache of eight rays (0x00A2C79B, 0x00A2C7AE, 0x00A2C7BF, 0x00A2C7CC, 0x00A2C7FB,
    // 0x00A2C80F, 0x00A2C81A, 0x00A2CB11) only hands back the value an earlier cast of the same two points gave, which the
    // fold gives again from the same hits. 0x00A2C8E0, 0x00A2C8F3 and 0x00A2C904: a placeable's factor, 0 for no object or one
    // that is not a placeable; 0x00A2C926: a tree's angle over 45; 0x00A2C93B: a static shape, else 0. 0x00A2C9AF, 0x00A2C9B3,
    // 0x00A2C9C3, 0x00A2C9ED, 0x00A2C9FD, 0x00A2CA0C, 0x00A2CA20 and 0x00A2CA35: the list of earlier static lengths and the
    // 0.5 test; 0x00A2CA58: near gives 1; 0x00A2CA7E and 0x00A2CA96: the surface row scales the angle where it is read.
    // 0x00A2CACF, 0x00A2CAE5 and 0x00A2CAF6: the walk stops at 1 and answers 1.
    #[test]
    fn the_query_folds_what_the_ray_meets_and_the_same_hits_give_the_same_answer() {
        assert_eq!(direct_occlusion(&[]), 0.0);
        let hits = [
            Occluder::Placeable(0.0),
            Occluder::Tree { angle: 22.5 },
            Occluder::Static {
                reach: 3.0,
                angle: 45.0,
                low: Some(50.0),
            },
            Occluder::Other,
        ];
        let once = direct_occlusion(&hits);
        assert_eq!(once, direct_occlusion(&hits), "what the cache would give back");
        // 0.5 from the tree, then half of what is left from the wall.
        assert!((once - 0.75).abs() < 1e-6);
        // A static hit near an earlier one is 1 and ends the walk, whatever follows.
        let near = [
            Occluder::Static {
                reach: 3.0,
                angle: 0.0,
                low: None,
            },
            Occluder::Static {
                reach: 3.4,
                angle: 0.0,
                low: None,
            },
            Occluder::Placeable(0.2),
        ];
        assert_eq!(direct_occlusion(&near), 1.0);
    }

    // 0x00A2C852: CollectRayHits(from = the sound, to = the listener), not the other way.
    #[test]
    fn the_ray_runs_from_the_sound_to_the_listener() {
        let (from, to) = ray_ends(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(from, [1.0, 2.0, 3.0]);
        assert_eq!(to, [4.0, 5.0, 6.0]);
    }
}
