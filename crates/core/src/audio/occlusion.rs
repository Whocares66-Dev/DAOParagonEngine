//! Occlusion: `SoundManager::TestOcclusion`, `SoundOcclusionCache::Query`, `SoundEventInstance::SmoothOcclusion`.

use crate::gui::GameMode;
use crate::math::Vec3;

// --- Occlusion (SoundManager::TestOcclusion 0x005B7220, SoundEventInstance::SmoothOcclusion 0x005B6EB0, SoundOcclusionCache::Query 0x00A2C700) ---
//
// The engine casts a ray from the listener to the event itself (`World::CollectRayHits` 0x00648BD0 under mask 0x1024,
// every shape met) and folds the shapes' factors into a direct occlusion in 0 to 1, which it smooths at 1.2 per second
// and hands to FMOD. The host casts the ray and reads the tables; these are the fold, the test and the smoothing.

/// How fast the applied occlusion follows its target, per second: the double at 0x00AFEBC0, the float 1.2 widened
/// (0x3FF3333340000000), so read as the float (`sound_settings` row 2 says the same and the loader skips it).
const SPEED: f32 = 1.2;
/// What a surface's `LowOcclusionFactor` is scaled by (0x00A2CA9C): the double at 0x00AE7FF0, the float 0.01 widened
/// (0x3F847AE140000000).
const LOW_FACTOR_SCALE: f32 = 0.01;
/// At its start a sound farther than this times its farthest distance is not tested (the double at 0x00AFEBD0).
const START_REACH: f64 = 1.25;
/// The modulus of the roll, `rand() % 100` (0x005B7378).
pub const ROLL_MODULUS: i32 = 0x64;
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

/// `CCCreature::PlayMovementSoundInstance` (0x006AA940): the occludable byte (+0xBD) a footstep's or a foley's slot instance
/// is given before it is stopped, resolved and started: set (0x006AA98C), and cleared where the creature is the controlled
/// one (`IsControlled` 0x006A7D30, the party's controlled creature, 0x006AA99C). `Load` may clear it again for a voice
/// category ([`occludable_category`]); nothing sets it back. The instance stays 3-D at the body's emitter either way: only
/// the occlusion test (`TestOcclusion` 0x005B7220, [`occlusion_passes_gates`]) is refused.
pub fn play_movement_sound_instance(controlled: bool, category: &str) -> bool {
    !controlled && occludable_category(category)
}

/// A shape the ray met, as `Query` kinds it from the shape's mask (bit 0x4 first, then 0x1000, then 0x20).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Occluder {
    /// A placeable, with its `placeable_types` `OcclusionFactor` (the object's +0x674; 0 for none).
    Placeable(f32),
    /// A tree (mask bit 0x1000) with its hit's edge angle in degrees (record +0x30).
    Tree { angle: f32 },
    /// The level's static geometry, with the length of the hit's position vector ([`occluder_reach`]: `Query` takes the
    /// square root of the squared position at hit +0x08..0x10, not of the offset from the ray's start: the exe's own
    /// distance).
    ///
    /// Its factor is the hit's edge angle over 45 (`RaycastReportAll::onHit` 0x00828400 writes it for a sphere, box and
    /// capsule; a box's is capped at 45), times the surface's `LowOcclusionFactor` x 0.01 (`sound_geometry_mat_types`
    /// row at hit +0x38) when that row is read (0x00A2CA7E..0x00A2CAB0).
    Static { reach: f32, angle: f32, low: Option<f32> },
    /// Any other shape.
    Other,
}

/// A static hit's reach as `SoundOcclusionCache::Query` (0x00A2C700) works it out: the hit's position (+0x08..0x10,
/// copied at 0x00A2C964) squared and summed on the x87 stack (0x00A2C975..0x00A2C983) and stored as a float, then its
/// square root (`_CIsqrt` 0x00A2C98D) stored as a float: one rounding for the sum, one for the root.
pub fn occluder_reach(point: Vec3) -> f32 {
    let (x, y, z) = (f64::from(point.x), f64::from(point.y), f64::from(point.z));
    let squared = (x * x + y * y + z * z) as f32;
    f64::from(squared).sqrt() as f32
}

/// The direct occlusion of the shapes a ray met (`SoundOcclusionCache::Query` 0x00A2C700's fold), in the order met:
/// `occ + (1 - occ) f` for each shape's factor f, worked on the x87 stack and stored as a float each step (0x00A2CAAE..
/// 0x00A2CABE), stopping once it is 1 or more (0x00A2CACF). A static shape within half a metre of an earlier static one's
/// reach is f = 1 (the exe's own test, whatever its intent); else its factor is its edge angle over 45, times the surface's
/// `LowOcclusionFactor` x [`LOW_FACTOR_SCALE`] where its row is read. The answer is the fold
/// where it is below 1 and 1 otherwise, a NaN included (0x00A2CAEF..0x00A2CAF6: `JP` takes both 1 or more and unordered to the 1).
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
                    let slope = angle / 45.0;
                    low.map_or(slope, |low| {
                        (f64::from(low) * f64::from(LOW_FACTOR_SCALE) * f64::from(slope)) as f32
                    })
                }
            }
            Occluder::Other => 0.0,
        };
        let occ = f64::from(occlusion);
        occlusion = ((1.0 - occ) * f64::from(f) + occ) as f32;
        if occlusion >= 1.0 {
            break;
        }
    }
    if occlusion < 1.0 { occlusion } else { 1.0 }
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
            let step = f64::from(dt) * f64::from(SPEED);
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

/// The gates of `SoundManager::TestOcclusion` (0x005B7220), each a return that leaves the instance alone: the manager's
/// occlusion switch (+0x55, 0x005B7235), the instance's occludable byte (+0xBD, 0x005B7242), the mode not being the party
/// picker's (0x005B724C: 0xC) and the instance being 3-D (+0x18 equal to 1, 0x005B7256).
pub fn occlusion_passes_gates(enabled: bool, occludable: bool, mode: GameMode, spatial: bool) -> bool {
    enabled && occludable && mode != GameMode::PartyPicker && spatial
}

/// The ends of the ray `SoundOcclusionCache::Query` casts: from its first argument, the sound's position, to its second, the
/// listener's (0x00A2C852: `World::CollectRayHits` from = the sound, to = the listener; the caller 0x005B7220 passes them so).
pub fn occlusion_ray_ends(sound: Vec3, listener: Vec3) -> (Vec3, Vec3) {
    (sound, listener)
}

#[cfg(test)]
mod clip_sound_tests {
    use super::*;

    // PlayMovementSoundInstance 0x006AA940: +0xBD set at 0x006AA98C, cleared for the controlled creature at 0x006AA99C.
    #[test]
    fn a_movement_sound_is_occludable_unless_its_creature_is_the_controlled_one() {
        assert!(play_movement_sound_instance(false, "footsteps"));
        assert!(!play_movement_sound_instance(true, "footsteps"));
        assert!(play_movement_sound_instance(false, "foley"));
        assert!(!play_movement_sound_instance(true, "foley"));
    }

    // The flag is set before Resolve; Load (0x005BAB98) only clears it, for the conversation and narration voices.
    #[test]
    fn a_movement_sound_of_a_voice_category_is_not_occludable_even_uncontrolled() {
        for category in ["voconversation", "vonarration"] {
            assert!(!play_movement_sound_instance(false, category), "{category}");
            assert!(!play_movement_sound_instance(true, category), "{category}");
        }
        assert!(
            play_movement_sound_instance(false, "voambient"),
            "only those two are cleared"
        );
    }
}

#[cfg(test)]
mod occlusion_tests {
    use super::*;

    fn wall(reach: f32, angle: f32, low: Option<f32>) -> Occluder {
        Occluder::Static { reach, angle, low }
    }

    // 0x00A2C898: no shapes on the ray, the fold is never entered and the answer is the 0 it started from.
    #[test]
    fn query_0x00a2c700_with_no_shapes_is_zero() {
        assert_eq!(direct_occlusion(&[]), 0.0);
    }

    // 0x00A2CAAE..0x00A2CABE: occ + (1 - occ) f for each shape in the order met, worked wide and stored as a float.
    #[test]
    fn query_0x00a2c700_folds_each_factor_into_what_is_left() {
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Placeable(0.5)]),
            0.75
        );
        let (a, b) = (0.1f32, 0.3f32);
        let wide = ((1.0 - f64::from(a)) * f64::from(b) + f64::from(a)) as f32;
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(a), Occluder::Placeable(b)]),
            wide
        );
    }

    // 0x00A2C913: a placeable's factor is its OcclusionFactor; one with no object gives 0 and leaves the fold alone.
    #[test]
    fn query_0x00a2c700_a_placeable_gives_its_occlusion_factor() {
        assert_eq!(direct_occlusion(&[Occluder::Placeable(0.25)]), 0.25);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Placeable(0.0)]),
            0.5
        );
    }

    // 0x00A2C92B: a tree's factor is its edge angle over 45.
    #[test]
    fn query_0x00a2c700_a_tree_gives_its_edge_angle_over_45() {
        assert_eq!(direct_occlusion(&[Occluder::Tree { angle: 9.0 }]), 9.0 / 45.0);
        assert_eq!(direct_occlusion(&[Occluder::Tree { angle: 22.5 }]), 0.5);
    }

    // The doubles at 0x00AFEBC0 (SmoothOcclusion's rate) and 0x00AE7FF0 (Query's surface scale) are the floats 1.2 and
    // 0.01 widened, their bytes as the exe holds them.
    #[test]
    fn the_occlusion_doubles_are_widened_floats() {
        assert_eq!(f64::from(SPEED).to_bits(), 0x3FF3_3333_4000_0000);
        assert_eq!(f64::from(LOW_FACTOR_SCALE).to_bits(), 0x3F84_7AE1_4000_0000);
    }

    // 0x00A2CA5A..0x00A2CAA2: a static shape's angle over 45, times LowOcclusionFactor x 0.01 where the row is read.
    #[test]
    fn query_0x00a2c700_a_static_shape_is_its_angle_scaled_by_its_surface() {
        assert_eq!(direct_occlusion(&[wall(10.0, 22.5, None)]), 0.5);
        let slope = 30.0f32 / 45.0;
        let scaled = (f64::from(40.0f32) * f64::from(LOW_FACTOR_SCALE) * f64::from(slope)) as f32;
        assert_eq!(direct_occlusion(&[wall(10.0, 30.0, Some(40.0))]), scaled);
        assert_eq!(direct_occlusion(&[wall(10.0, 30.0, Some(0.0))]), 0.0);
    }

    // 0x00A2C9E2: a static reach strictly within 0.5 of an earlier one's is a factor of 1; at 0.5 or more it is scaled.
    #[test]
    fn query_0x00a2c700_a_static_shape_near_an_earlier_one_is_full() {
        assert_eq!(direct_occlusion(&[wall(10.0, 0.0, None), wall(10.4, 0.0, None)]), 1.0);
        assert_eq!(direct_occlusion(&[wall(10.0, 0.0, None), wall(9.6, 0.0, None)]), 1.0);
        assert_eq!(direct_occlusion(&[wall(10.0, 0.0, None), wall(10.5, 0.0, None)]), 0.0);
        // Any earlier static reach counts, not only the last.
        assert_eq!(
            direct_occlusion(&[wall(10.0, 0.0, None), wall(20.0, 0.0, None), wall(10.2, 0.0, None)]),
            1.0
        );
        // A tree or a placeable between has no reach.
        assert_eq!(
            direct_occlusion(&[Occluder::Tree { angle: 0.0 }, wall(10.0, 0.0, None)]),
            0.0
        );
    }

    // 0x00A2C941..0x00A2C98D: a static reach is the length of the hit's position, summed once and rooted once.
    #[test]
    fn query_0x00a2c700_a_static_reach_is_the_length_of_the_hits_position() {
        assert_eq!(occluder_reach(Vec3 { x: 3.0, y: 4.0, z: 0.0 }), 5.0);
        assert_eq!(
            occluder_reach(Vec3 {
                x: 0.0,
                y: -12.0,
                z: 5.0
            }),
            13.0
        );
        let (x, y, z) = (1.1f32, 2.2f32, 3.3f32);
        let sum = (f64::from(x) * f64::from(x) + f64::from(y) * f64::from(y) + f64::from(z) * f64::from(z)) as f32;
        assert_eq!(occluder_reach(Vec3 { x, y, z }), f64::from(sum).sqrt() as f32);
    }

    // 0x00A2C93B: a shape of none of the three kinds is a factor of 0.
    #[test]
    fn query_0x00a2c700_another_shape_leaves_the_fold() {
        assert_eq!(direct_occlusion(&[Occluder::Other]), 0.0);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Other, Occluder::Other]),
            0.5
        );
    }

    // 0x00A2CACF and 0x00A2CAEF: the walk stops at the first shape that brings it to 1 or more, and the answer is 1.
    #[test]
    fn query_0x00a2c700_stops_at_one_and_never_passes_it() {
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(1.0), Occluder::Placeable(-5.0)]),
            1.0,
            "a later shape counts for nothing"
        );
        assert_eq!(direct_occlusion(&[Occluder::Placeable(2.0)]), 1.0);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Tree { angle: 90.0 }]),
            1.0
        );
    }

    // 0x00A2C560 (called each pass by SoundManager::Update 0x005BD880): every cached ray is marked empty, so the next
    // pass's query of the same segment casts it afresh: a wall added, moved or removed since gives the new answer, and
    // the sound's target follows it.
    #[test]
    fn invalidate_0x00a2c560_a_later_pass_answers_the_walls_as_they_are_now() {
        let mut state = OcclusionState::default();
        // First pass: a wall stands on the ray.
        state.store(direct_occlusion(&[wall(5.0, 22.5, None)]));
        assert_eq!(state.applied(), 0.5);
        // Next pass, same two ends: the wall is gone, and the answer is not the earlier pass's.
        let now = direct_occlusion(&[]);
        assert_eq!(now, 0.0);
        state.store(now);
        state.smooth_occlusion(10.0);
        assert_eq!(state.applied(), 0.0);
        // A pass later the wall is back, moved and turned: its new factor, not either earlier answer.
        let back = direct_occlusion(&[wall(7.0, 9.0, None)]);
        assert_eq!(back, 9.0 / 45.0);
        state.store(back);
        state.smooth_occlusion(10.0);
        assert_eq!(state.applied(), back);
    }

    // 0x00A2CAF6: an unordered compare takes the JP to the 1, so a fold that is not a number answers 1.
    #[test]
    fn query_0x00a2c700_a_fold_that_is_not_a_number_is_one() {
        assert_eq!(direct_occlusion(&[Occluder::Placeable(f32::NAN)]), 1.0);
        assert_eq!(
            direct_occlusion(&[Occluder::Placeable(f32::NAN), Occluder::Placeable(0.0)]),
            1.0
        );
    }

    // 0x00A2C852 with 0x005B7387: the ray runs from the sound's position to the listener's.
    #[test]
    fn query_0x00a2c700_casts_from_the_sound_to_the_listener() {
        let sound = Vec3 { x: 1.0, y: 2.0, z: 3.0 };
        let listener = Vec3 {
            x: -4.0,
            y: 5.0,
            z: 0.5,
        };
        assert_eq!(occlusion_ray_ends(sound, listener), (sound, listener));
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

    /// A state applying `applied` with `target` as its target: the first test snaps, the second only sets the target.
    fn occlusion_at(applied: f32, target: f32) -> OcclusionState {
        let mut s = OcclusionState::default();
        s.store(applied);
        assert_eq!(s.applied(), applied, "the first test snaps");
        s.store(target);
        assert_eq!(s.applied(), applied, "a test after it only sets the target");
        s
    }

    /// One step of the glide as the exe computes it: dt x 1.2 (the double), the sum stored as a float.
    fn glided(applied: f32, dt: f32, up: bool) -> f32 {
        let step = f64::from(dt) * f64::from(SPEED);
        (if up {
            f64::from(applied) + step
        } else {
            f64::from(applied) - step
        }) as f32
    }

    // SmoothOcclusion 0x005B6EBD: at the target it returns at once, whatever dt.
    #[test]
    fn at_its_target_the_occlusion_does_not_move() {
        let mut s = occlusion_at(0.3, 0.3);
        for dt in [1.0, 0.0, -1.0] {
            s.smooth_occlusion(dt);
            assert_eq!(s.applied(), 0.3);
        }
    }

    // SmoothOcclusion 0x005B6ED2 → 0x005B6F2D: dt of 0 or less snaps to the target.
    #[test]
    fn no_time_snaps_the_occlusion_to_its_target() {
        let mut s = occlusion_at(0.8, 0.2);
        s.smooth_occlusion(0.0);
        assert_eq!(s.applied(), 0.2);
        let mut s = occlusion_at(0.2, 0.8);
        s.smooth_occlusion(-0.5);
        assert_eq!(s.applied(), 0.8);
    }

    // SmoothOcclusion 0x005B6F09..0x005B6F27: below the target it rises by dt x 1.2 (0x00AFEBC0) and stays short of it.
    #[test]
    fn below_its_target_the_occlusion_rises_at_1_2_a_second() {
        let mut s = occlusion_at(0.0, 1.0);
        s.smooth_occlusion(0.25);
        let first = glided(0.0, 0.25, true);
        assert_eq!(s.applied(), first);
        assert!((first - 0.3).abs() < 1e-6);
        s.smooth_occlusion(0.25);
        assert_eq!(s.applied(), glided(first, 0.25, true));
    }

    // SmoothOcclusion 0x005B6EE3..0x005B6F05: above the target it falls by dt x 1.2 and stays short of it.
    #[test]
    fn above_its_target_the_occlusion_falls_at_1_2_a_second() {
        let mut s = occlusion_at(0.8, 0.0);
        s.smooth_occlusion(0.25);
        let first = glided(0.8, 0.25, false);
        assert_eq!(s.applied(), first);
        assert!((first - 0.5).abs() < 1e-6);
        s.smooth_occlusion(0.25);
        assert_eq!(s.applied(), glided(first, 0.25, false));
    }

    // SmoothOcclusion 0x005B6F07, 0x005B6F29 → 0x005B6F2D: a step past the target lands on it, rising or falling.
    #[test]
    fn a_step_past_the_target_lands_on_it() {
        let mut s = occlusion_at(0.0, 0.5);
        s.smooth_occlusion(1.0);
        assert_eq!(s.applied(), 0.5);
        let mut s = occlusion_at(1.0, 0.25);
        s.smooth_occlusion(1.0);
        assert_eq!(s.applied(), 0.25);
    }

    // SmoothOcclusion 0x005B6F05 (falling) and 0x005B6F27 (rising) keep a step that lands exactly on the target; then
    // 0x005B6EBD holds it.
    #[test]
    fn a_step_landing_on_the_target_is_kept_and_held() {
        let target = glided(0.0, 0.5, true);
        let mut s = occlusion_at(0.0, target);
        s.smooth_occlusion(0.5);
        assert_eq!(s.applied(), target);
        s.smooth_occlusion(0.5);
        assert_eq!(s.applied(), target);
        let target = glided(1.0, 0.5, false);
        let mut s = occlusion_at(1.0, target);
        s.smooth_occlusion(0.5);
        assert_eq!(s.applied(), target);
        s.smooth_occlusion(0.5);
        assert_eq!(s.applied(), target);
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

    // 0x005B7385: `JG` refuses only a roll above s_testPercent; one equal to it is cast for, and every roll of
    // `rand() % 100` is below the shipped 100 (0x00BF981C).
    #[test]
    fn a_roll_equal_to_s_test_percent_is_cast_for_and_every_roll_is() {
        let mut s = OcclusionState::default();
        let equal = TestInputs {
            roll: TEST_PERCENT,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(false, &equal), Verdict::Query);
        for roll in 0..ROLL_MODULUS {
            assert_eq!(
                s.test_occlusion(false, &TestInputs { roll, ..inputs() }),
                Verdict::Query
            );
        }
    }

    // 0x005B730C: an inaudible sound's skip sets the snap flag alone; its target (+0x24) is not written.
    #[test]
    fn an_inaudible_skip_leaves_the_target_where_it_was() {
        let mut s = occlusion_at(0.2, 0.6);
        let quiet = TestInputs {
            audibility: 0.0,
            occlusion: s.applied(),
            ..inputs()
        };
        assert_eq!(s.test_occlusion(false, &quiet), Verdict::Return);
        s.smooth_occlusion(-1.0);
        assert_eq!(s.applied(), 0.6, "the target the last store gave is still the target");
    }

    // 0x005B72A4..0x005B72BF: at its start, a sound whose position is beyond 1.25 times its max from the listener is not
    // tested, and the reach test runs before the inaudible test, so the snap flag is not set by it.
    #[test]
    fn the_start_reach_test_returns_before_the_inaudible_test_and_sets_no_snap() {
        let mut s = occlusion_at(0.2, 0.2);
        let far_and_quiet = TestInputs {
            start_distance: 30.0,
            audibility: 0.0,
            occlusion: 0.2,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(true, &far_and_quiet), Verdict::Return);
        s.store(0.7);
        assert_eq!(s.applied(), 0.2, "no snap was set: the result only becomes the target");
    }

    // SoundManager::Update 0x005BD952 then 0x005BDBEB: each call smooths the instance by its dt first and tests it after, so
    // the test's answer is only the target of the next call's glide.
    #[test]
    fn update_0x005bd880_smooths_an_instance_by_dt_before_it_tests_it() {
        let mut s = occlusion_at(0.0, 1.0);
        s.smooth_occlusion(0.25);
        let after_one = glided(0.0, 0.25, true);
        assert_eq!(s.applied(), after_one, "0x005BD952: by the call's dt");
        s.store(0.0);
        assert_eq!(s.applied(), after_one, "the test after it moves nothing this call");
        s.smooth_occlusion(0.5);
        assert_eq!(
            s.applied(),
            0.0,
            "the next call glides to the new target and stops on it"
        );
        // An instance that never played is smoothed as well (the call is before `IsPlaying`): at its target, nothing moves.
        let mut idle = OcclusionState::default();
        idle.smooth_occlusion(0.25);
        assert_eq!(idle.applied(), 0.0);
    }

    // SoundManager::Update 0x005BDBE3: the walk's test passes `atStart` false (PUSH 0x0), so a playing instance beyond the
    // start's reach is still tested, and an inaudible one is not.
    #[test]
    fn update_0x005bd880_tests_a_playing_instance_as_past_its_start() {
        let mut s = OcclusionState::default();
        assert!(s.take_start(), "the start's own test, 0x005BAE11");
        let at_start = s.take_start();
        assert!(!at_start, "every call of the walk after it");
        let far = TestInputs {
            start_distance: 30.0,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(at_start, &far), Verdict::Query);
        let quiet = TestInputs {
            audibility: 0.0,
            ..inputs()
        };
        assert_eq!(s.test_occlusion(at_start, &quiet), Verdict::Return);
    }

    // SoundManager::Update 0x005BD9EC: an instance that is not playing has its snap byte (+0xC1) set, so the first test once
    // it plays lands at once instead of gliding.
    #[test]
    fn update_0x005bd880_an_instance_that_was_not_playing_snaps_at_its_next_test() {
        let mut s = OcclusionState::default();
        s.smooth_occlusion(1.0);
        s.store(0.75);
        assert_eq!(s.applied(), 0.75, "the first result is applied whole");
        s.store(0.25);
        assert_eq!(s.applied(), 0.75, "while it plays on, a result only moves the target");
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
        assert!(occlusion_passes_gates(true, true, GameMode::Explore, true));
        assert!(
            !occlusion_passes_gates(false, true, GameMode::Explore, true),
            "0x005B7235"
        );
        assert!(
            !occlusion_passes_gates(true, false, GameMode::Explore, true),
            "0x005B7242"
        );
        assert!(
            !occlusion_passes_gates(true, true, GameMode::PartyPicker, true),
            "0x005B724C"
        );
        assert!(
            !occlusion_passes_gates(true, true, GameMode::Explore, false),
            "0x005B7256"
        );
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
        let (from, to) = occlusion_ray_ends(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0));
        assert_eq!(from, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(to, Vec3::new(4.0, 5.0, 6.0));
    }
}
