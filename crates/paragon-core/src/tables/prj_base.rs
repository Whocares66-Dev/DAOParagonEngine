//! One row a projectile type.

use super::table;

table! { prj_base = 1006 {
    /// Flight requires an initial speed, as read at launch (0x007E80E0).
    initial_speed: Float "InitialSpeed" 0x883650AA, absent by reader;
    /// ProjectileEntry::Load (0x007E68C0) keeps the constructor's 0 where absent.
    acceleration: Float "Acceleration" 0xFD480C46, absent 0.0;
    /// ProjectileEntry::Load (0x007E68C0) keeps the constructor's 0 where absent.
    min_speed: Float "MinSpeed" 0xDB26D384, absent 0.0;
    /// ProjectileEntry::Load (0x007E68C0) keeps the constructor's 0 where absent.
    top_speed: Float "TopSpeed" 0xFD919690, absent 0.0;
    /// ProjectileEntry::Load (0x007E68C0) leaves the flag clear where absent.
    simulation: Bool "Simulation" 0xA2166177, absent false;
    /// The launch read (0x007E80E0) keeps the constructor's 0 where absent.
    mass: Float "Mass" 0x90FC93BB, absent 0.0;
    /// ProjectileEntry::Load (0x007E68C0) leaves the flag clear where absent.
    static_collisions: Bool "StaticCollisions" 0x73E07C85, absent false;
    /// ProjectileEntry::Load (0x007E68C0) leaves the flag clear where absent.
    dynamic_collisions: Bool "DynamicCollisions" 0x97CA5911, absent false;
    /// ProjectileEntry::Load (0x007E68C0) keeps the constructor's 0 where absent.
    impact_timeout: Float "ImpactTimeout" 0x0796E13B, absent 0.0;
    /// CProjectile::Launch (0x007E80E0) starts the flight event only for a nonempty path.
    sound_flying: Text "SoundFlying" 0xE9D96D07, absent by reader;
    /// The impact (0x007E912A) plays no sound when this cell cannot be read.
    sound_mat_type: Int "SoundMatType" 0x35DB27AA, absent by reader;
} }
