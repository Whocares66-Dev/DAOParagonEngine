//! Projectile row data and straight-flight prediction.

use crate::world::game::Data;

/// prj_base's, which the hosts read rows of too.
pub const TABLE_PROJECTILES: i32 = 1006;

/// The frame the flight PREDICTIONS ([`Flight::seconds_to`]) step at, 60 Hz. The engine steps by its
/// own frame's `dt` (`CProjectile::UpdateFlying`, 0x007E9170), and Paragon's ability projectiles do too (scripting.rs,
/// [`Flight::step`] with the frame's dt); a prediction is a frame's quantum off.
const FLIGHT_STEP: f32 = 1.0 / 60.0;

/// A projectile's flight, prj_base's `InitialSpeed`, `Acceleration`, `MinSpeed` and `TopSpeed` (m/s and m/s²), the
/// engine's own integration (`CProjectile::UpdateFlying`, 0x007E9170, launch 0x007E80E0; DAOLib dev/EFFECTS.md, "Flight
/// integration", read 2026-10-22): the launch sets the velocity to `InitialSpeed` × the direction and moves nothing;
/// each later frame the speed is `|v| + Acceleration × dt`, raised to `MinSpeed` and cut to `TopSpeed`, the velocity
/// re-aimed at the destination, and the position moved by `v × dt`, or set to the destination when the remainder is
/// under a step. The speed is kept from frame to frame, so the floor lifts it once and the acceleration is added on
/// top: Arcane Bolt (InitialSpeed 5, MinSpeed 15, Acceleration 10) flies 15 + 10 t, not max(15, 5 + 10 t). The swept
/// collision and the over-1000 m removal are the host's. A `Simulation` row skips all that: its velocity gains `Mass` x
/// (0, 0, -9.81) x dt (the three floats at 0x00C11840, read 2026-11-02), nothing re-aims it and no arrival test ends
/// it; [`crate::game::combat::projectile::Flying`] flies both.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub initial: f32,
    pub acceleration: f32,
    pub min: f32,
    pub top: f32,
    /// prj_base's `Simulation` (ballistic): the velocity falls by `mass` x gravity, the speed rules are not used.
    pub simulation: bool,
    /// prj_base's `Mass` (read at the launch, 0x007E80E0): the ballistic path's scale, not a force's.
    pub mass: f32,
    /// prj_base's `StaticCollisions` (+0x38): whether the flight is swept against the level (0x007E8C10).
    pub static_collisions: bool,
    /// prj_base's `DynamicCollisions` (+0x39): whether the flight is also swept for the objects it passes through
    /// (0x007E8C10 part 2: the traps' and ballistas' bolts hit a creature in their way though no static shape stops
    /// them).
    pub dynamic_collisions: bool,
    /// The row's model's length (+0x46C, `LoadModel` 0x007E7390): a stopped projectile sits that far, in part, into
    /// what it hit ([`crate::game::combat::projectile::stuck_depth`]). 0 until the host has the model.
    pub length: f32,
    /// The row's model's width (+0x470, `LoadModel` 0x007E7633): above 0.1 (the double at 0x00AE7D70) the dynamic sweep
    /// casts two more rays that far to either side (0x007E8D87). 0 when the host reads no models.
    pub width: f32,
}

impl Flight {
    /// A prj_base row's flight; none for row 0 or a row the cache has not loaded. The columns are those
    /// `ProjectileCache::ProjectileEntry::Load` (0x007E68C0) reads into the cache entry (ModelName, Acceleration,
    /// MinSpeed, TopSpeed, ImpactTimeout, the two collisions, Simulation, AlphaFade), each cell the entry's
    /// constructor's 0 where the row lacks it (0x007E8AB0) and taken as read, a negative MinSpeed or a TopSpeed of 0
    /// included; the cache itself (`CreateEntry` 0x007E8B30) is the M2DA reads' own. `InitialSpeed` and `Mass` are the
    /// launch's reads (0x007E80E0) into the projectile's constructor's 0.0.
    ///
    /// Left: a row without `InitialSpeed` gives no flight here, where the exe makes a projectile of speed 0; every
    /// vanilla prj_base row has the cell, and the uses take a flight's presence as their projectile's.
    pub fn read(data: &dyn Data, projectile: i32) -> Option<Self> {
        if projectile <= 0 {
            return None;
        }
        let float = |c: &str| data.m2da_float(TABLE_PROJECTILES, c, projectile, "");
        let flag = |c: &str| {
            data.m2da_int(TABLE_PROJECTILES, c, projectile, "")
                .is_some_and(|s| s != 0)
        };
        Some(Self {
            initial: float("InitialSpeed")?,
            acceleration: float("Acceleration").unwrap_or(0.0),
            min: float("MinSpeed").unwrap_or(0.0),
            top: float("TopSpeed").unwrap_or(0.0),
            simulation: flag("Simulation"),
            mass: float("Mass").unwrap_or(0.0),
            static_collisions: flag("StaticCollisions"),
            dynamic_collisions: flag("DynamicCollisions"),
            length: data.projectile_length(projectile).unwrap_or(0.0),
            width: data.projectile_width(projectile).unwrap_or(0.0),
        })
    }

    /// One frame's speed from the running one: `|v| + Acceleration × dt`, then the floor, then the top (0x007E9170).
    /// The sum is worked by the float unit wide and rounded to a float once (`FMUL` 0x007E923B, `FADD` 0x007E924A,
    /// `FSTP` 0x007E924E); the floor is taken where the sum is not above it or not a number (`TEST AH,0x5 / JNP`
    /// 0x007E9265, 0x007E92C1), the top where it is not under the floored speed or that is not a number (`TEST AH,0x41
    /// / JNZ` 0x007E92AC): `max` then `min`, as Rust's own leave a NaN.
    pub fn step(&self, speed: f32, dt: f32) -> f32 {
        let raw = (f64::from(speed.abs()) + f64::from(self.acceleration) * f64::from(dt)) as f32;
        raw.max(self.min).min(self.top)
    }

    /// The seconds the projectile takes to fly `distance` metres, frame by frame: it arrives on the frame whose step
    /// is more than the remainder (the position snaps to the destination). A straight flight at a fixed destination.
    pub fn seconds_to(&self, distance: f32) -> f32 {
        let mut remaining = distance.max(0.0);
        let mut v = self.initial;
        let mut frames = 0u32;
        // An hour at most: a flight that never moves ends there.
        for _ in 0..216_000 {
            v = self.step(v, FLIGHT_STEP);
            frames += 1;
            let step = v * FLIGHT_STEP;
            if remaining <= step {
                break;
            }
            remaining -= step;
        }
        frames as f32 * FLIGHT_STEP
    }
}
