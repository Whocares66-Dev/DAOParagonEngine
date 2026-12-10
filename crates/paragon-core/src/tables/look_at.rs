//! look_at (m2da_base 229): the eyes, head and body look-at settings.

use super::table;

table! { look_at = 229 {
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the center clip to construct a part.
    look_center_animation: Int "LookCenterAnimation", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the up clip to construct a part.
    lookup_animation: Int "LookupAnimation", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the down clip to construct a part.
    look_down_animation: Int "LookDownAnimation", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the minimum yaw to construct a part.
    min_animation_yaw: Float "MinAnimationYaw", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the maximum yaw to construct a part.
    max_animation_yaw: Float "MaxAnimationYaw", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the minimum pitch to construct a part.
    min_animation_pitch: Float "MinAnimationPitch", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the maximum pitch to construct a part.
    max_animation_pitch: Float "MaxAnimationPitch", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the minimum turning speed to construct a part.
    min_speed: Float "MinSpeed", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the maximum turning speed to construct a part.
    max_speed: Float "MaxSpeed", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the slow angle to construct a part.
    slow_angle: Float "SlowAngle", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the fast angle to construct a part.
    fast_angle: Float "FastAngle", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the yaw limit to construct a part.
    max_allowed_yaw: Float "MaxAllowedYaw", absent by reader;
    /// `LookAt::PartConfig::Load` 0x007F5C40 requires the pitch limit to construct a part.
    max_allowed_pitch: Float "MaxAllowedPitch", absent by reader;
} }
