//! A cloth's wind and its run gate (issue #363; DAOLib dev/SCENE.md section 8, the exe read as `ObjectNodeCloth`
//! 0x00563950 and `ClothWind` 0x00586850): what the game decides for a banner, a flag or a tent's cloth before PhysX
//! steps it.
//!
//! - **The wind** is the level's: each cloth takes the `.wnd`'s cloth block once, at its first update (the sample
//!   interval is 10000 s, 0x00AFB900), and runs [`GustTrain`] (`ClothWind::Update`) from then on, handing the cloth
//!   `direction * strength` as its wind acceleration (0x005865B0, 0x00563CA3).
//! - **The run gate** (0x00563A3A-0x00563B93): the cloth steps only while its centre is within 100 m of the camera
//!   (`d^2 <= 10000.0`, 0x00BF87B0) and its object is shown; otherwise it is made static and keeps its last pose, and
//!   steps again when the test passes.
//!
//! The level's wind a cloth samples (settled, #169): `ClothWind::SampleWorldWind` asks the scene's `SpeedTreeWorld` for a
//! wind proxy (`CreateWindProxy` 0x00536570: `WindProxy` 0x0052E630 draws `rand() / 32767` once, and
//! `GetWindByFraction` 0x0052D060 takes
//! `wind[trunc(5 * (fraction - 1e-5))]` of the five `CSpeedTreeWind::WindInstance`s, re-picked by `UpdateWindProxies`
//! 0x005324E0 when `SetWind` 0x005329C0 gives the world a new wind), and reads that instance's strength (the smoother's
//! +0x48) and direction (+0x54, +0x64, +0x74). `LoadWnd` 0x00A57680 gives all five the file's `WndStrength` and
//! `WndDirection` (`SetStrengthAndDirection` 0x00A56450, `all` true, which fills both the target and the current of each
//! smoother), and nothing advances them afterwards: `SpeedTreeWorld::Update` 0x0052E5A0 calls `Advance` only when
//! `g_debugSpeedTreeWorldTime` (0x00C31668) has grown by 0.001, and nothing in the exe writes it. So every instance
//! answers the file's strength and direction for ever, the pick changes nothing seen, and
//! [`GustTrain::sample_world_wind`] taking them from the block is the exe's. The proxy's `rand()` is the only trace of the
//! pick, one draw of the C runtime's stream a cloth, which no game rule observes.
//!
//! Inferred (#169): the generator's seed.

use crate::math::Vec3;

/// The area's world wind (`EC::ChunkManager::LoadWind` 0x005C8830): `load` run on the area's wind name
/// (`EnvAreaGlobalwindResRef`, `ReadGlobalWindName` 0x005CFD60). An empty name gives none and loads nothing (0x005C8833:
/// the `SpeedTreeWorld` is switched off, 0x005C88CE); a load that fails gives none too (0x005C88B5). The answer replaces
/// the area's earlier wind (0x005C8869, 0x005C887B). What `load` stands for is the exe's making of the wind and its
/// instances (`CSpeedTreeWind::Create` 0x00A57610, `WindInstance` 0x00A572E0) and the file's load into them
/// (`LoadWnd` 0x00A57680). `load` is generic so the host takes from the file what the cloth
/// samples ([`GustTrain::sample_world_wind`]). The exe's `CSpeedTreeWind` simulation behind it is not ported: nothing
/// advances it (the module's head), and the trees' own wind is the SpeedTree DLL's.
pub fn world_wind<T>(name: &str, load: impl FnOnce(&str) -> Option<T>) -> Option<T> {
    if name.is_empty() {
        return None;
    }
    load(name)
}

/// A cloth farther than this from the camera (centre to eye, squared; 0x00BF87B0 is 10000.0) is made static.
pub const RUN_DISTANCE_SQUARED: f32 = 10000.0;

/// `ClothWindChannel::Advance`'s clamp on dt (0x00AF70B0, 0x00AFAFF8).
const MOST_STEP: f32 = 0.05;

/// The world sample interval the cloth's blueprint gives (0x00AFB900): the level's wind is read once per cloth.
const SAMPLE_INTERVAL: f32 = 10000.0;

/// `PhysicsCloth::GetBoundingSphere`'s halving of the bounds' min + max for the centre: the double at 0x00AE70F8
/// (read at 0x008307FC).
const BOUNDS_HALF: f32 = 0.5;

/// A level's `.wnd` cloth block, as DAOLib's reader gives it (the app fills it from the file).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ClothWindBlock {
    pub response: f32,
    pub response_limit: f32,
    pub strength: f32,
    pub gust_strength: [f32; 2],
    pub gust_duration: [f32; 2],
    pub gust_interval: [f32; 2],
    pub gust_direction_change: f32,
    pub gust_axis_ratio: [f32; 3],
    /// The level's wind, `WndStrength` and `WndDirection`.
    pub world_strength: f32,
    pub world_direction: [f32; 3],
}

/// The generator of `RandomFloatInRange` and the gust directions: MSVC's `rand` on its own stream (\[0x00C32238\],
/// 0x00586770), never seeded in the game; the seed is inferred.
#[derive(Debug, Clone)]
pub struct ClothRandom(u32);

impl Default for ClothRandom {
    fn default() -> Self {
        Self(1)
    }
}

impl ClothRandom {
    fn raw(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        ((self.0 >> 16) & 0x7FFF) as f32
    }

    /// `RandomFloatInRange` (0x00586770): the next 15 bits times the double at 0x00AF7EB0 (1/32767 as a float, widened),
    /// kept as a float (0x00586791-0x0058679A), then `(most - least) * that + least` on the x87, rounded to a float once
    /// (0x0058679D-0x005867B0).
    fn random_float_in_range(&mut self, [least, most]: [f32; 2]) -> f32 {
        let unit = (f64::from(self.raw()) * crate::random::UNIT_SCALE) as f32;
        ((f64::from(most) - f64::from(least)) * f64::from(unit) + f64::from(least)) as f32
    }

    /// A gust direction component (`ClothWind::Update` 0x00586983-0x005869EB): the 15 bits times the double at
    /// 0x00AF7EB8 (2/32767 as a float, widened; read at 0x0058698D), less 1, rounded to a float once.
    fn signed(&mut self) -> f32 {
        (f64::from(self.raw()) * crate::random::SIGNED_UNIT_SCALE - 1.0) as f32
    }
}

/// One of the wind's four channels (`ClothWindChannel`): a value chasing its target.
#[derive(Debug, Clone, Copy, Default)]
struct Channel {
    target: f32,
    current: f32,
    last_step: f32,
    last_dt: f32,
}

impl Channel {
    fn set(&mut self, value: f32) {
        self.target = value;
    }

    /// `ClothWindChannel::Advance` (0x00586270): the current value goes `(dt * response) * (target - current)` nearer
    /// (one rounding to a float, 0x00586291-0x0058629E), dt cut to 0.05 s only when greater (a NaN dt stays,
    /// 0x0058627C). With a limit (any but 0; a NaN limit counts, 0x005862B0), a step strictly larger than the last
    /// (0x005862DA), with dt and the last dt both positive (0x005862E9, 0x005862F9), is held to `limit` per second:
    /// the rate is raised to `-limit` and then cut to `limit`, each only on an ordered compare (0x00586322, 0x00586337),
    /// so a negative limit gives `limit` and a NaN limit leaves the rate. The step and dt are kept.
    fn advance(&mut self, dt: f32, response: f32, limit: f32) {
        let dt = if dt > MOST_STEP { MOST_STEP } else { dt };
        let mut step =
            ((f64::from(dt) * f64::from(response)) * (f64::from(self.target) - f64::from(self.current))) as f32;
        if limit != 0.0 {
            if step.abs() > self.last_step.abs() && dt > 0.0 && self.last_dt > 0.0 {
                let mut rate = step / dt;
                if -limit > rate {
                    rate = -limit;
                }
                if rate > limit {
                    rate = limit;
                }
                step = rate * dt;
            }
            self.last_step = step;
            self.last_dt = dt;
        }
        self.current += step;
    }
}

/// A cloth's wind (`GraphicsStructures::ClothWind`, 0x005867C0 and 0x00586850): a base wind taken from the level once,
/// and a train of gusts and calms over it, smoothed by four channels (strength and the direction's three).
#[derive(Debug, Clone)]
pub struct GustTrain {
    block: ClothWindBlock,
    /// Seconds to the next sample of the level (+0x5C): 0 at the start, so the first update samples.
    sample_in: f32,
    /// The base direction (+0x00) and strength (+0x60).
    direction: Vec3,
    base_strength: f32,
    /// The current gust's extra strength (+0x64), the seconds left of the gust or calm (+0x68), whether in a gust
    /// (+0x6C) and its direction offset (+0x70).
    extra: f32,
    left: f32,
    in_gust: bool,
    offset: Vec3,
    strength: Channel,
    axes: [Channel; 3],
}

impl GustTrain {
    /// A train over the level's `.wnd` (flags +0x50, +0x51 and +0x52 on, as every cloth's blueprint leaves them
    /// 0x0058E581-0x0058E599). With no wind file, nothing blows.
    ///
    /// The state is `ClothWind::ClothWind`'s (0x005867C0): the direction (+0x00) and everything else zero, and its
    /// `Reset` (0x005864E0, called at 0x00586847) leaves the gust, the sample countdown and all four channels zero.
    pub fn new(block: ClothWindBlock) -> Self {
        Self {
            block,
            sample_in: 0.0,
            direction: Vec3::ZERO,
            base_strength: 0.0,
            extra: 0.0,
            left: 0.0,
            in_gust: false,
            offset: Vec3::ZERO,
            strength: Channel::default(),
            axes: [Channel::default(); 3],
        }
    }

    /// The level's block this train was made over.
    pub fn block(&self) -> &ClothWindBlock {
        &self.block
    }

    /// `SampleWorldWind` (0x005865F0): the base direction is the gust offset (+0x70) plus the level's, normalised by
    /// `Vector3::Normalized` (0x00451A30, called at 0x00586727: (1, 0, 0) for a squared length of 1e-6 or less), and
    /// set as the three direction channels' targets (+0x90, +0xA0, +0xB0); the base strength (+0x60) is the level's
    /// (+0x58) times the block's (+0x18).
    pub fn sample_world_wind(&mut self) {
        let world = Vec3::from_array(self.block.world_direction);
        self.direction = (self.offset + world).normalized();
        self.base_strength = self.block.world_strength * self.block.strength;
        for (channel, value) in self.axes.iter_mut().zip(self.direction.to_array()) {
            channel.set(value);
        }
    }

    /// `ClothWind::Update` (0x00586850): the time left of the gust or calm and the sample countdown go down by dt; a
    /// countdown below 0 samples the level (0x00586895-0x005868AB, a NaN does not). Time left below 0 (0x005868B4, a NaN
    /// is not) ends a gust (no extra strength, the base direction as the targets, no offset, a calm of the interval's
    /// length) or ends a calm (a gust's strength and length drawn, its offset the normalised random direction times the
    /// direction change, the targets the base direction plus the offset, normalised). Then the strength's target is the
    /// extra plus the base, and all four channels advance by dt.
    pub fn update(&mut self, dt: f32, random: &mut ClothRandom) {
        self.left -= dt;
        self.sample_in -= dt;
        if self.sample_in < 0.0 {
            self.sample_world_wind();
            self.sample_in = SAMPLE_INTERVAL;
        }
        if self.left < 0.0 {
            if self.in_gust {
                // A calm: no extra strength, the base direction again.
                self.extra = 0.0;
                for (channel, value) in self.axes.iter_mut().zip(self.direction.to_array()) {
                    channel.set(value);
                }
                self.offset = Vec3::ZERO;
                self.left = random.random_float_in_range(self.block.gust_interval);
                self.in_gust = false;
            } else {
                self.extra = random.random_float_in_range(self.block.gust_strength);
                self.left = random.random_float_in_range(self.block.gust_duration);
                // The draws r1, r2, r3 go to z, y, x of the axis ratio's vector (0x0058694D-0x005869FF).
                let (r1, r2, r3) = (random.signed(), random.signed(), random.signed());
                let [ratio_x, ratio_y, ratio_z] = self.block.gust_axis_ratio;
                // Normalised by `Vector3::Normalized` (CALL 0x00451A30 at 0x00586A02: (1, 0, 0) when too short), then
                // scaled by the direction change and kept so (0x00586A0D-0x00586A2F): the offset a later sample adds.
                let unit = Vec3::new(r3 * ratio_x, r2 * ratio_y, r1 * ratio_z).normalized();
                self.offset = unit * self.block.gust_direction_change;
                // The base direction plus the offset, normalised likewise (0x00586A32-0x00586A4A).
                let turned = (self.offset + self.direction).normalized();
                for (channel, value) in self.axes.iter_mut().zip(turned.to_array()) {
                    channel.set(value);
                }
                self.in_gust = true;
            }
        }
        self.strength.set(self.extra + self.base_strength);
        let (response, limit) = (self.block.response, self.block.response_limit);
        self.strength.advance(dt, response, limit);
        for channel in &mut self.axes {
            channel.advance(dt, response, limit);
        }
    }

    /// `GetWindVector` (0x005865B0): the direction channels each times the strength channel; the direction is not
    /// renormalised after the smoothing.
    pub fn get_wind_vector(&self) -> Vec3 {
        Vec3::new(self.axes[0].current, self.axes[1].current, self.axes[2].current) * self.strength.current
    }
}

/// `PhysicsCloth::GetBoundingSphere`'s centre (0x00830780): the middle of the vertices' box, its least and greatest
/// corners summed and halved (the double 0.5 at 0x00AE70F8, read at 0x008307FC), not the vertices' mean.
pub fn bounding_sphere_centre(low: Vec3, high: Vec3) -> Vec3 {
    (low + high) * BOUNDS_HALF
}

/// `PhysicsCloth::GetBoundingSphere`'s radius (0x00830780): the length of the vertices' box's half extents
/// (`NxBounds3::getExtents`, then `NxVec3::magnitude`), so the sphere holds the whole box. The frustum culler tests this
/// sphere at [`bounding_sphere_centre`] for the cloth's view gate ([`cloth_runs`]).
pub fn bounding_sphere_radius(low: Vec3, high: Vec3) -> f32 {
    ((high - low) * BOUNDS_HALF).length()
}

/// The run gate's distance test (0x00563A1A-0x00563A73): the camera less the sphere's centre, `(y^2 + x^2) + z^2` on the
/// x87 and stored as a float, is near unless it is greater than [`RUN_DISTANCE_SQUARED`] (`TEST AH, 0x41` takes less,
/// equal and unordered alike), so a NaN is near.
pub fn is_near(apart: Vec3) -> bool {
    let [x, y, z] = apart.to_array().map(f64::from);
    let squared = ((y * y + x * x) + z * z) as f32;
    squared.partial_cmp(&RUN_DISTANCE_SQUARED) != Some(std::cmp::Ordering::Greater)
}

/// Whether a cloth steps this frame (`ObjectNodeCloth::Update` 0x00563950): only while its simulation is on (the node's
/// +0x447, read at 0x00563AC3; on from its constructor 0x00564EB0, at 0x00564FF3, and switched by `EnableSimulation`
/// 0x00563570 and `DisableSimulation` 0x00563590), and then only while its object is shown and the camera is not far
/// (0x00563B6A-0x00563B93). A cloth whose simulation is off leaves its update there, its wind not advanced, and keeps its
/// pose; the far flag is measured before that test either way (0x00563A63, 0x00563A6C).
///
/// `in_view` is the frustum culler's gate (`simulateGate`, set in the constructor): the scene's culler
/// (`Renderer::IGenericMeshFrustumCuller::TestNode` 0x00A24930, a cloth being a node of kind 10) tests the cloth's
/// bounding sphere ([`bounding_sphere_centre`], [`bounding_sphere_radius`]) against the camera's frustum each time it
/// is asked of the node, clears the gate where the sphere is outside and sets it where it is not. A cloth out of view is
/// therefore made static where it is, its wind not advanced, and wakes when it is seen again; one the culler has not
/// been asked of keeps the gate as it stands. The shadow casters' culler has a `TestNode` of its own
/// (`CShadowCasterCuller::TestNode`), which answers true for a cloth without touching the gate, so only the view's
/// frustum decides it.
pub fn cloth_runs(simulating: bool, shown: bool, in_view: bool, far: bool) -> bool {
    simulating && shown && in_view && !far
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x005C8833 to 0x005C883D, 0x005C88CE: an empty wind name gives no world wind, and nothing is loaded.
    #[test]
    fn an_area_without_a_wind_name_has_no_world_wind_and_loads_nothing() {
        let wind: Option<()> = world_wind("", |_| panic!("load"));
        assert!(wind.is_none());
    }

    /// While a cloth's simulation is off it shall never step; while it is on it shall step only when its object is
    /// shown, its bounding sphere is in the camera's frustum and the camera is not far.
    /// [ObjectNodeCloth::Update 0x00563950: the leave at 0x00563AC3, the gate at 0x00563B6A-0x00563B93;
    /// IGenericMeshFrustumCuller::TestNode 0x00A24930 writes the view gate]
    #[test]
    fn a_cloth_steps_only_while_on_shown_in_view_and_near() {
        for shown in [false, true] {
            for in_view in [false, true] {
                for far in [false, true] {
                    let case = format!("shown {shown}, in view {in_view}, far {far}");
                    assert!(!cloth_runs(false, shown, in_view, far), "{case}");
                    assert_eq!(
                        cloth_runs(true, shown, in_view, far),
                        shown && in_view && !far,
                        "{case}"
                    );
                }
            }
        }
    }

    /// `GetBoundingSphere` (0x00830780): the radius is the box's half diagonal, so a box of 6 by 8 by 0 has one of 5.
    #[test]
    fn the_radius_is_the_boxs_half_diagonal() {
        assert_eq!(
            bounding_sphere_radius(Vec3::new(-3.0, 0.0, 2.0), Vec3::new(3.0, 8.0, 2.0)),
            5.0
        );
    }

    /// The run gate (0x00563A5E): `TEST AH, 0x41` takes equal as near and an unordered compare (a NaN distance) too; the
    /// squares are summed above float precision and only the sum is rounded (0x00563A2E-0x00563A56).
    #[test]
    fn the_run_gate_takes_equal_and_nan_as_near_and_sums_before_rounding() {
        let limit = RUN_DISTANCE_SQUARED.sqrt();
        assert!(is_near(Vec3::new(limit, 0.0, 0.0)));
        assert!(!is_near(Vec3::new(limit + 0.01, 0.0, 0.0)));
        assert!(is_near(Vec3::new(f32::NAN, 0.0, 0.0)));
        // A square of 0.0175 is under half a float's step at 10000 and is lost alone; two of them together pass it.
        assert!(is_near(Vec3::new(limit, 0.0175, 0.0)));
        assert!(!is_near(Vec3::new(limit, 0.0175, 0.0175)));
    }

    /// `GetBoundingSphere` (0x00830780): the centre is the middle of the box, not the mean.
    #[test]
    fn the_centre_is_the_middle_of_the_box() {
        assert_eq!(
            bounding_sphere_centre(Vec3::new(-1.0, 0.0, 2.0), Vec3::new(3.0, 4.0, 2.0)),
            Vec3::new(1.0, 2.0, 2.0)
        );
    }

    fn block() -> ClothWindBlock {
        // Redcliffe's (lak200d_13380.wnd, read with ghilana): response 10, limit 7, strength 0, gusts of 2 for 0.1 to
        // 0.2 s every 0.1 to 0.2 s, direction change 0.15, axis ratio (1, 1, 0.2), the wind (-0.877, -0.481, 0).
        ClothWindBlock {
            response: 10.0,
            response_limit: 7.0,
            strength: 0.0,
            gust_strength: [2.0, 2.0],
            gust_duration: [0.1, 0.2],
            gust_interval: [0.1, 0.2],
            gust_direction_change: 0.15,
            gust_axis_ratio: [1.0, 1.0, 0.2],
            world_strength: 1.0,
            world_direction: [-0.877, -0.481, 0.0],
        }
    }

    #[test]
    fn a_channel_chases_its_target_and_clamps_dt() {
        let mut c = Channel::default();
        c.set(1.0);
        c.advance(1.0, 2.0, 0.0);
        // dt is held to 0.05: a step of 1 * 0.05 * 2.
        assert!((c.current - 0.1).abs() < 1e-6);
    }

    #[test]
    fn a_limit_holds_a_growing_step_to_its_rate() {
        let mut c = Channel::default();
        c.set(100.0);
        c.advance(0.05, 10.0, 7.0);
        // The first step has no earlier dt to compare with; it is kept whole and recorded.
        assert!((c.current - 50.0).abs() < 1e-4);
        c.target = 1000.0;
        c.advance(0.05, 10.0, 7.0);
        // The step grew: held to limit * dt.
        assert!((c.current - 50.35).abs() < 1e-3);
    }

    /// A channel chasing `target` from 0, having last stepped `last_step` over `last_dt`.
    fn channel(target: f32, last_step: f32, last_dt: f32) -> Channel {
        Channel {
            target,
            current: 0.0,
            last_step,
            last_dt,
        }
    }

    /// 0x00586274-0x0058628D: dt is cut to [`MOST_STEP`] only when greater; at or under it, dt is used as given.
    #[test]
    fn the_dt_is_cut_only_past_the_cap() {
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(MOST_STEP, 2.0, 0.0);
        assert_eq!(c.current, ((f64::from(MOST_STEP) * 2.0) * 1.0) as f32);
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(0.03, 2.0, 0.0);
        assert_eq!(c.current, ((f64::from(0.03f32) * 2.0) * 1.0) as f32);
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(0.2, 2.0, 0.0);
        assert_eq!(c.current, ((f64::from(MOST_STEP) * 2.0) * 1.0) as f32);
    }

    /// 0x0058627C: an unordered compare keeps a NaN dt; the step is NaN, not one of 0.05 s.
    #[test]
    fn a_nan_dt_is_not_cut() {
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(f32::NAN, 2.0, 0.0);
        assert!(c.current.is_nan());
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(f32::NAN, 2.0, 7.0);
        assert!(c.last_dt.is_nan());
    }

    /// 0x00586291-0x0058629E: the step is `(dt * response) * (target - current)` rounded to a float once.
    #[test]
    fn the_step_is_rounded_once() {
        let mut c = Channel {
            target: 1.1,
            current: 0.3,
            last_step: 0.0,
            last_dt: 0.0,
        };
        c.advance(0.03, 7.3, 0.0);
        let step = ((f64::from(0.03f32) * f64::from(7.3f32)) * (f64::from(1.1f32) - f64::from(0.3f32))) as f32;
        assert_eq!(c.current, 0.3 + step);
    }

    /// 0x005862B0 -> 0x005863C3: with no limit the step is taken and the last step and dt stay as they were.
    #[test]
    fn with_no_limit_nothing_is_remembered() {
        let mut c = channel(1.0, 5.0, 0.5);
        c.advance(0.05, 10.0, 0.0);
        assert_eq!(c.current, ((f64::from(0.05f32) * 10.0) * 1.0) as f32);
        assert_eq!((c.last_step, c.last_dt), (5.0, 0.5));
    }

    /// 0x005862DA -> 0x00586382: a step no larger than the last is taken whole and remembered.
    #[test]
    fn a_smaller_step_is_taken_whole() {
        let mut c = channel(1.0, 10.0, 0.05);
        c.advance(0.05, 10.0, 2.0);
        assert_eq!(c.current, 0.5);
        assert_eq!((c.last_step, c.last_dt), (0.5, 0.05));
    }

    /// 0x005862E9 -> 0x00586397: a larger step over a dt that is not positive is taken whole and remembered.
    #[test]
    fn a_step_over_no_time_is_taken_whole() {
        let mut c = channel(1.0, 0.0, 0.05);
        c.advance(-0.01, 10.0, 2.0);
        let step = ((f64::from(-0.01f32) * 10.0) * 1.0) as f32;
        assert_eq!(c.current, step);
        assert_eq!((c.last_step, c.last_dt), (step, -0.01));
    }

    /// 0x005862F9 -> 0x005863AE: a larger step with no positive last dt is taken whole and remembered.
    #[test]
    fn a_first_step_is_taken_whole() {
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(0.05, 10.0, 2.0);
        assert_eq!(c.current, 0.5);
        assert_eq!((c.last_step, c.last_dt), (0.5, 0.05));
    }

    /// 0x00586302-0x0058637C: a larger step, dt and the last dt positive, is held to `limit` per second either way, and
    /// the held step is what is remembered.
    #[test]
    fn a_larger_step_is_held_to_the_rate() {
        for (target, held) in [(1.0, 2.0f32 * 0.05), (-1.0, -2.0f32 * 0.05)] {
            let mut c = channel(target, 0.01, 0.05);
            c.advance(0.05, 10.0, 2.0);
            assert_eq!(c.current, held);
            assert_eq!((c.last_step, c.last_dt), (held, 0.05));
        }
    }

    /// 0x00586322, 0x00586337: the rate is raised to `-limit`, then cut to `limit`: a negative limit gives `limit`.
    #[test]
    fn a_negative_limit_gives_the_limit() {
        for target in [1.0, -1.0] {
            let mut c = channel(target, 0.01, 0.05);
            c.advance(0.05, 10.0, -2.0);
            assert_eq!(c.current, -2.0f32 * 0.05);
        }
    }

    /// 0x005862B0: a NaN limit takes the limited path; 0x00586322 and 0x00586337 leave the rate on unordered compares.
    #[test]
    fn a_nan_limit_leaves_the_rate() {
        let mut c = channel(1.0, 0.01, 0.05);
        c.advance(0.05, 10.0, f32::NAN);
        let step = ((f64::from(0.05f32) * 10.0) * 1.0) as f32;
        let kept = step / 0.05 * 0.05;
        assert_eq!(c.current, kept);
        assert_eq!((c.last_step, c.last_dt), (kept, 0.05));
    }

    /// 0x005862DA: a step exactly as large as the last is not held.
    #[test]
    fn an_equal_step_is_not_held() {
        let mut c = channel(1.0, 0.5, 0.05);
        c.advance(0.05, 10.0, 2.0);
        assert_eq!(c.current, 0.5);
        assert_eq!(c.last_step, 0.5);
    }

    /// A train whose channels stand at these currents (and targets elsewhere).
    fn train_at(axes: [f32; 3], strength: f32) -> GustTrain {
        let mut train = GustTrain::new(block());
        for (channel, value) in train.axes.iter_mut().zip(axes) {
            channel.current = value;
            channel.target = 100.0;
        }
        train.strength.current = strength;
        train.strength.target = 100.0;
        train
    }

    /// 0x005865B0-0x005865DD: each axis's current times the strength's current, one float product each.
    #[test]
    fn the_wind_is_each_axis_times_the_strength() {
        let train = train_at([0.3, -0.7, 1.9], 2.5);
        assert_eq!(train.get_wind_vector(), Vec3::new(0.3 * 2.5, -0.7 * 2.5, 1.9 * 2.5));
    }

    /// 0x005865B0-0x005865DD: the targets are never read; a target the current has not reached does not show.
    #[test]
    fn the_targets_do_not_show() {
        let mut train = train_at([0.0, 1.0, 0.0], 3.0);
        let before = train.get_wind_vector();
        for channel in &mut train.axes {
            channel.target = -50.0;
        }
        train.strength.target = 0.0;
        assert_eq!(train.get_wind_vector(), before);
        assert_eq!(before, Vec3::new(0.0, 3.0, 0.0));
    }

    /// 0x005865B0-0x005865DD: the direction is not renormalised; a short direction gives a short wind.
    #[test]
    fn the_direction_is_not_renormalised() {
        let train = train_at([0.3, 0.4, 0.0], 2.0);
        let wind = train.get_wind_vector();
        assert_eq!(wind, Vec3::new(0.3 * 2.0, 0.4 * 2.0, 0.0));
        assert!((wind.length() - 1.0).abs() < 1e-6, "{wind:?}");
    }

    /// MSVC's `rand` step (0x00586776-0x0058677C).
    fn next_seed(seed: u32) -> u32 {
        seed.wrapping_mul(0x343FD).wrapping_add(0x269EC3)
    }

    /// The seed whose next step is `next`: the step undone with the multiplier's inverse mod 2^32.
    fn seed_before(next: u32) -> u32 {
        let mut inverse: u32 = 0x343FD;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(0x343FD_u32.wrapping_mul(inverse)));
        }
        next.wrapping_sub(0x269EC3).wrapping_mul(inverse)
    }

    /// 0x00586791-0x0058679A: the 15 bits of `seed` times 1/32767 in double, kept as a float.
    fn unit_of(seed: u32) -> f32 {
        (f64::from((seed >> 16) & 0x7FFF) * crate::random::UNIT_SCALE) as f32
    }

    /// 0x00586771-0x00586781: each call steps the stream once.
    #[test]
    fn each_draw_steps_the_stream_once() {
        let mut random = ClothRandom(1);
        random.random_float_in_range([0.0, 1.0]);
        assert_eq!(random.0, next_seed(1));
        random.random_float_in_range([3.0, 5.0]);
        assert_eq!(random.0, next_seed(next_seed(1)));
    }

    /// 0x00586786-0x0058679A: the draw is bits 16-30 of the new seed times 1/32767, kept as a float.
    #[test]
    fn the_draw_is_fifteen_bits_over_32767() {
        for seed in [1u32, 12345, 0xDEAD_BEEF] {
            let mut random = ClothRandom(seed);
            assert_eq!(random.random_float_in_range([0.0, 1.0]), unit_of(next_seed(seed)));
        }
    }

    /// 0x0058679D-0x005867B0: `(hi - lo) * unit + lo`, rounded to a float once.
    #[test]
    fn the_range_is_lerped_and_rounded_once() {
        for seed in [1u32, 777, 0x1234_5678] {
            let (lo, hi) = (0.1f32, 0.7f32);
            let unit = unit_of(next_seed(seed));
            let wide = ((f64::from(hi) - f64::from(lo)) * f64::from(unit) + f64::from(lo)) as f32;
            assert_eq!(ClothRandom(seed).random_float_in_range([lo, hi]), wide);
        }
    }

    /// A draw of 0 gives `lo` exactly; a draw of 0x7FFF gives `hi`.
    #[test]
    fn the_ends_are_reached() {
        let at_zero = seed_before(0);
        let at_top = seed_before(0x7FFF << 16);
        assert_eq!(next_seed(at_zero), 0);
        assert_eq!(next_seed(at_top) >> 16, 0x7FFF);
        assert_eq!(ClothRandom(at_zero).random_float_in_range([0.1, 0.2]), 0.1);
        assert_eq!(ClothRandom(at_top).random_float_in_range([0.1, 0.2]), 0.2);
    }

    /// Bounds high first are no error: the same formula lands between them.
    #[test]
    fn reversed_bounds_land_between() {
        for seed in [1u32, 99, 0xCAFE_F00D] {
            let unit = unit_of(next_seed(seed));
            let got = ClothRandom(seed).random_float_in_range([0.7, 0.1]);
            let wide = ((f64::from(0.1f32) - f64::from(0.7f32)) * f64::from(unit) + f64::from(0.7f32)) as f32;
            assert_eq!(got, wide);
            assert!((0.1..=0.7).contains(&got), "{got}");
        }
    }

    #[test]
    fn redcliffe_blows_only_in_gusts() {
        let mut train = GustTrain::new(block());
        let mut random = ClothRandom::default();
        let mut most = 0.0f32;
        for _ in 0..600 {
            train.update(1.0 / 60.0, &mut random);
            most = most.max(train.get_wind_vector().length());
        }
        // The base is the level's strength times the block's, 0: only the gusts move it, and the smoothing keeps them
        // below the gust's own strength.
        assert!(most > 0.1 && most <= 2.05, "{most}");
        assert_eq!(train.base_strength, 0.0);
    }

    #[test]
    fn the_level_is_sampled_once() {
        let mut train = GustTrain::new(block());
        let mut random = ClothRandom::default();
        train.update(0.016, &mut random);
        assert!((train.sample_in - SAMPLE_INTERVAL).abs() < 1.0);
        assert!((train.direction - Vec3::new(-0.877, -0.481, 0.0).normalized()).length() < 1e-5);
    }

    /// 0x00586712-0x0058672F: the base direction is the gust offset plus the world's direction, normalised.
    #[test]
    fn the_base_direction_is_the_offset_plus_the_worlds_normalised() {
        let mut train = GustTrain::new(block());
        train.offset = Vec3::new(0.0, 0.0, 2.0);
        train.sample_world_wind();
        let sum = Vec3::new(-0.877, -0.481, 2.0);
        let k = 1.0 / sum.length_squared().sqrt();
        assert!((train.direction - sum * k).length() < 1e-6, "{:?}", train.direction);
    }

    /// `Vector3::Normalized` (0x00451A30): a sum of squared length 1e-6 or less is (1, 0, 0), not zero.
    #[test]
    fn a_vanishing_wind_points_along_x() {
        for way in [[0.0, 0.0, 0.0], [0.0, 0.0, 5e-4]] {
            let mut train = GustTrain::new(ClothWindBlock {
                world_direction: way,
                ..block()
            });
            train.direction = Vec3::new(0.0, 1.0, 0.0);
            train.sample_world_wind();
            assert_eq!(train.direction, Vec3::X, "{way:?}");
            assert_eq!(
                [train.axes[0].target, train.axes[1].target, train.axes[2].target],
                [1.0, 0.0, 0.0]
            );
        }
    }

    /// 0x00586732-0x00586749: the direction's x, y and z become the three channels' targets; their currents stay.
    #[test]
    fn the_direction_becomes_the_channels_targets_only() {
        let mut train = GustTrain::new(ClothWindBlock {
            world_direction: [0.0, 3.0, 4.0],
            ..block()
        });
        for (i, channel) in train.axes.iter_mut().enumerate() {
            channel.current = i as f32 + 0.5;
        }
        train.sample_world_wind();
        let targets: Vec<f32> = train.axes.iter().map(|c| c.target).collect();
        let currents: Vec<f32> = train.axes.iter().map(|c| c.current).collect();
        assert!((targets[0]).abs() < 1e-6 && (targets[1] - 0.6).abs() < 1e-6 && (targets[2] - 0.8).abs() < 1e-6);
        assert_eq!(currents, vec![0.5, 1.5, 2.5]);
    }

    /// 0x00586701, 0x00586755-0x0058675B: the base strength is the world's strength times the block's.
    #[test]
    fn the_base_strength_is_the_worlds_times_the_blocks() {
        let mut train = GustTrain::new(ClothWindBlock {
            strength: 2.0,
            world_strength: 3.0,
            ..block()
        });
        train.sample_world_wind();
        assert_eq!(train.base_strength, 6.0);
    }

    /// `ClothWind::ClothWind` (0x005867C0, 0x0095BA40) and its `Reset` (0x00586525-0x0058655A): all four channels'
    /// targets and currents are 0, so a new wind blows nothing.
    #[test]
    fn a_new_wind_blows_nothing() {
        let train = GustTrain::new(block());
        assert_eq!(train.get_wind_vector(), Vec3::ZERO);
        for channel in train.axes.iter().chain([&train.strength]) {
            assert_eq!((channel.target, channel.current), (0.0, 0.0));
        }
    }

    /// 0x005867C4-0x005867D1: the base direction is zero, not (1, 0, 0); `Reset` copies the zeroed +0x18 into the base
    /// strength (0x005864F4-0x005864F8).
    #[test]
    fn a_new_wind_has_no_direction_or_strength() {
        let train = GustTrain::new(ClothWindBlock {
            strength: 3.0,
            world_strength: 2.0,
            ..block()
        });
        assert_eq!(train.direction, Vec3::ZERO);
        assert_eq!(train.base_strength, 0.0);
    }

    /// `Reset` (0x005864ED-0x00586518): no gust, no extra strength, no time left and no offset; so the first update
    /// that moves time on starts a gust.
    #[test]
    fn a_new_wind_is_out_of_a_gust() {
        let mut train = GustTrain::new(block());
        assert!(!train.in_gust);
        assert_eq!((train.extra, train.left, train.offset), (0.0, 0.0, Vec3::ZERO));
        train.update(0.016, &mut ClothRandom::default());
        assert!(train.in_gust);
        assert_eq!(train.extra, 2.0);
    }

    /// `Reset` (0x0058651C): the sample countdown is 0, so a first update with a positive dt samples the level, and an
    /// update over no time neither samples nor draws.
    #[test]
    fn a_new_wind_samples_on_its_first_step() {
        let mut still = GustTrain::new(block());
        let mut random = ClothRandom::default();
        still.update(0.0, &mut random);
        assert_eq!(still.sample_in, 0.0);
        assert_eq!(still.direction, Vec3::ZERO);
        assert_eq!(random.0, ClothRandom::default().0);
        assert_eq!(still.get_wind_vector(), Vec3::ZERO);

        let mut train = GustTrain::new(ClothWindBlock {
            strength: 2.0,
            world_strength: 3.0,
            ..block()
        });
        train.update(0.016, &mut ClothRandom::default());
        assert_eq!(train.sample_in, SAMPLE_INTERVAL);
        assert_eq!(train.base_strength, 6.0);
        assert!((train.direction - Vec3::new(-0.877, -0.481, 0.0).normalized()).length() < 1e-6);
    }

    /// 0x0095BA40 and `ClothWindChannel::Reset` (0x005863E9-0x005863EE): no last step or dt, so the first step of a
    /// new wind is taken whole, not held to the response limit.
    #[test]
    fn a_new_wind_takes_its_first_step_whole() {
        let train = GustTrain::new(block());
        for channel in train.axes.iter().chain([&train.strength]) {
            assert_eq!((channel.last_step, channel.last_dt), (0.0, 0.0));
        }
        let mut train = GustTrain::new(ClothWindBlock {
            strength: 100.0,
            world_strength: 1.0,
            ..block()
        });
        train.update(0.016, &mut ClothRandom::default());
        // The target is the base 100 plus the gust's 2; a held step would be 7 * 0.016.
        let whole = ((f64::from(0.016f32) * 10.0) * 102.0) as f32;
        assert_eq!(train.strength.current, whole);
        assert_eq!((train.strength.last_step, train.strength.last_dt), (whole, 0.016));
    }

    /// `ClothWind::Update` (0x00586850) samples before it starts the first gust: the gust turns the sampled direction.
    #[test]
    fn the_first_gust_turns_the_sampled_direction() {
        let mut train = GustTrain::new(ClothWindBlock {
            world_direction: [0.0, 1.0, 0.0],
            ..block()
        });
        let mut random = ClothRandom::default();
        train.update(0.016, &mut random);
        assert_eq!(train.direction, Vec3::Y);
        // The offset is kept already scaled by the direction change (0x00586A2F).
        let turned = (train.offset + Vec3::Y).normalized();
        assert_eq!(targets_of(&train), turned.to_array());
    }

    fn targets_of(train: &GustTrain) -> [f32; 3] {
        [train.axes[0].target, train.axes[1].target, train.axes[2].target]
    }

    /// A gust direction component of the seed `seed` (0x00586983-0x005869EB): the 15 bits times 2/32767 in double, less
    /// 1, rounded once.
    fn signed_of(seed: u32) -> f32 {
        (f64::from((seed >> 16) & 0x7FFF) * crate::random::SIGNED_UNIT_SCALE - 1.0) as f32
    }

    /// A train that has sampled the level and will not sample again for a while.
    fn sampled(block: ClothWindBlock) -> GustTrain {
        let mut train = GustTrain::new(block);
        train.sample_world_wind();
        train.sample_in = 100.0;
        train
    }

    /// 0x00586883-0x005868AB: the countdown goes down by dt; only below 0 is the level sampled and the countdown
    /// restarted; at 0 or NaN nothing is sampled.
    #[test]
    fn the_level_is_sampled_only_below_zero() {
        let mut train = GustTrain::new(block());
        let mut random = ClothRandom::default();
        // No gust, so no offset joins the sample.
        train.left = 100.0;
        train.sample_in = 0.5;
        train.update(0.5, &mut random);
        assert_eq!(train.sample_in, 0.0);
        assert_eq!(train.direction, Vec3::ZERO);
        train.update(0.25, &mut random);
        assert_eq!(train.sample_in, SAMPLE_INTERVAL);
        assert_eq!(
            train.direction.to_array(),
            Vec3::from_array(block().world_direction).normalized().to_array()
        );

        let mut train = GustTrain::new(block());
        train.sample_in = f32::NAN;
        train.update(0.25, &mut random);
        assert_eq!(train.direction, Vec3::ZERO);
        assert!(train.sample_in.is_nan());
    }

    /// 0x005868B4-0x005868BC: time left of exactly 0 or NaN ends nothing: no draw, no switch, the targets kept.
    #[test]
    fn a_gust_ends_only_below_zero() {
        for left in [0.5, f32::NAN] {
            let mut train = sampled(block());
            train.left = left;
            let mut random = ClothRandom(7);
            train.update(0.5, &mut random);
            assert_eq!(random.0, 7);
            assert!(!train.in_gust);
            assert_eq!((train.extra, train.offset), (0.0, Vec3::ZERO));
            assert_eq!(targets_of(&train), train.direction.to_array());
        }
    }

    /// 0x005868CD-0x0058690F: a gust's end zeroes the extra and the offset, turns the targets back to the base
    /// direction and draws the calm's length from the interval, one draw.
    #[test]
    fn a_gust_ends_in_a_calm() {
        let block = ClothWindBlock {
            gust_interval: [0.3, 0.9],
            ..block()
        };
        let mut train = sampled(block);
        train.in_gust = true;
        train.extra = 5.0;
        train.offset = Vec3::new(1.0, 2.0, 3.0);
        for channel in &mut train.axes {
            channel.target = 9.0;
        }
        let mut random = ClothRandom(7);
        train.update(0.01, &mut random);
        assert_eq!(random.0, next_seed(7));
        assert_eq!(train.left, ClothRandom(7).random_float_in_range([0.3, 0.9]));
        assert!(!train.in_gust);
        assert_eq!((train.extra, train.offset), (0.0, Vec3::ZERO));
        assert_eq!(targets_of(&train), train.direction.to_array());
    }

    /// 0x00586919-0x00586945: a calm's end draws the gust's strength, then its length, and is in a gust.
    #[test]
    fn a_calm_ends_in_a_gust() {
        let block = ClothWindBlock {
            gust_strength: [1.0, 3.0],
            gust_duration: [0.3, 0.9],
            ..block()
        };
        let mut train = sampled(block);
        let mut random = ClothRandom(7);
        train.update(0.01, &mut random);
        let mut expected = ClothRandom(7);
        assert_eq!(train.extra, expected.random_float_in_range([1.0, 3.0]));
        assert_eq!(train.left, expected.random_float_in_range([0.3, 0.9]));
        assert!(train.in_gust);
        // Three more draws for the direction.
        assert_eq!(random.0, next_seed(next_seed(next_seed(expected.0))));
    }

    /// 0x0058694D-0x005869F2: the third draw times the ratio's x, the second its y, the first its z, each draw
    /// `r * 2/32767 - 1` rounded once.
    #[test]
    fn the_gust_direction_takes_the_draws_backwards() {
        let ratio = [1.0, 0.5, 0.2];
        let block = ClothWindBlock {
            gust_axis_ratio: ratio,
            gust_direction_change: 1.0,
            ..block()
        };
        let mut train = sampled(block);
        train.update(0.01, &mut ClothRandom(7));
        let s1 = next_seed(next_seed(next_seed(7)));
        let (s2, s3) = (next_seed(s1), next_seed(next_seed(s1)));
        let raw = [
            signed_of(s3) * ratio[0],
            signed_of(s2) * ratio[1],
            signed_of(s1) * ratio[2],
        ];
        assert_eq!(train.offset.to_array(), Vec3::from_array(raw).normalized().to_array());
        assert_eq!(signed_of(0), -1.0);
    }

    /// 0x00586A02-0x00586A2F: the offset is the normalised vector ((1, 0, 0) when too short) times the direction change,
    /// kept scaled: the next sample adds the scaled offset.
    #[test]
    fn the_offset_is_kept_scaled() {
        let block = ClothWindBlock {
            gust_axis_ratio: [0.0, 0.0, 0.0],
            gust_direction_change: 0.5,
            world_direction: [0.0, 1.0, 0.0],
            ..block()
        };
        let mut train = sampled(block);
        train.update(0.01, &mut ClothRandom(7));
        assert_eq!(train.offset, Vec3::new(0.5, 0.0, 0.0));
        train.sample_world_wind();
        assert_eq!(
            train.direction.to_array(),
            Vec3::new(0.5, 1.0, 0.0).normalized().to_array()
        );
    }

    /// 0x00586A32-0x00586A79: the targets are the base direction plus the offset, normalised by `Vector3::Normalized`:
    /// a sum that vanishes gives (1, 0, 0).
    #[test]
    fn the_gust_targets_are_the_turned_direction() {
        let block = ClothWindBlock {
            gust_axis_ratio: [0.0, 0.0, 0.0],
            gust_direction_change: 1.0,
            world_direction: [-1.0, 0.0, 0.0],
            ..block()
        };
        let mut train = sampled(block);
        assert_eq!(train.direction, -Vec3::X);
        train.update(0.01, &mut ClothRandom(7));
        assert_eq!(train.offset, Vec3::X);
        assert_eq!(targets_of(&train), [1.0, 0.0, 0.0]);
    }

    /// 0x00586A86-0x00586A95: the strength's target is the extra plus the base strength, every update.
    #[test]
    fn the_strength_target_is_the_extra_plus_the_base() {
        let mut train = GustTrain::new(ClothWindBlock {
            strength: 2.0,
            world_strength: 3.0,
            gust_strength: [1.5, 1.5],
            ..block()
        });
        let mut random = ClothRandom::default();
        train.update(0.01, &mut random);
        assert_eq!(train.strength.target, 7.5);
        train.left = 1.0;
        train.extra = 0.25;
        train.update(0.01, &mut random);
        assert_eq!(train.strength.target, 6.25);
    }

    /// 0x00586AAB-0x00586B11: all four channels advance by the update's dt with the block's response and limit.
    #[test]
    fn every_channel_advances_by_the_updates_dt() {
        let mut train = sampled(ClothWindBlock {
            strength: 2.0,
            world_strength: 3.0,
            response: 4.0,
            response_limit: 0.0,
            ..block()
        });
        train.left = 1.0;
        train.update(0.02, &mut ClothRandom(7));
        let step = |target: f32| ((f64::from(0.02f32) * 4.0) * f64::from(target)) as f32;
        assert_eq!(train.strength.current, step(6.0));
        for channel in &train.axes {
            assert_eq!(channel.current, step(channel.target));
        }
        // A limit of 0 keeps no last step (`ClothWindChannel::Advance` 0x005862B0); the block's limit is passed.
        assert_eq!(train.strength.last_dt, 0.0);
    }
}
