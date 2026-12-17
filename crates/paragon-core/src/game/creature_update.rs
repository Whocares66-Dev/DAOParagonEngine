//! A creature's update as `CCCreature::Update` (0x006BE4B0) gates it: one place for the tests every per-creature pass
//! (perception, threat, regeneration, the heartbeat and roam checks) shares, and the two engine events that function
//! raises itself, EVENT_TYPE_HEARTBEAT2 and EVENT_TYPE_ROAM_DIST_EXCEEDED.
//!
//! The function's shape, read in the exe: nothing at all unless the creature is active (+0x2C5) and, in the dialogue
//! mode, not a participant of the conversation. `World_Update` (0x0064B010) runs it only for the objects of the AI
//! level lists, so a creature at level -1 is not updated ([`crate::ai::ai_level::updated`]). Then, in order: the
//! idle-twitch and ambient timers; the effects' ageing; corpse decay; **if `Combatant` (+0xBD4) is 0**:
//! `UpdatePerception`, and **if the statue byte (+0xC94) is 0**: the threat table, the approach timer,
//! `CheckRoamDistance`, regeneration, the melee rings and the party's update; then, outside both, the heartbeat; then
//! the commands' step.
//!
//! The creature's other per-frame function, vtable slot 0x160 (`CCCreature` 0x006BD4D0, which the address library names
//! `RefreshIsInParty`), runs in the same frames: the throttle, then (outside the Combatant block) the in-party
//! attribute (+0x4F8, from `CCParty::IsInParty`: [`crate::game::party::membership::in_party`]), the movement-sound
//! state ([`movement_sound_gait`]), the animation events, the body tilt and look-at ([`crate::animation::tilt`],
//! [`crate::animation::look_at`]), the corpse decay ([`crate::game::combat::decay`]), the melee rings' centres
//! ([`crate::game::combat::melee_ring`]), and, for a Combatant of 0, the combat attribute (+0x508), the target
//! (+0x518), the stats' cooldowns (`TickCooldowns`, properties.rs), the quickbar, the selection ring, the pool member's
//! state ([`refresh_input_effect_groups`] is its controlled-creature part) and the hand items' stealth; and last the
//! fade and the controller's extents. The attribute reads are the world's own state here; the rest are the host's.

mod ambient;
mod client;
mod effects;
mod events;
mod movement_sound;
mod turn;

pub use ambient::{ambient, ambient_branch, ambient_idle_row, member_within_range_2d};
pub use client::{LEVEL, client_update, client_update_combatant_block, refresh_shown_level};
pub(crate) use effects::mark_effects_dirty;
pub use effects::{refresh_input_effect_groups, refresh_pool_member_state};
pub use events::{HEARTBEAT2, ROAM_DIST_EXCEEDED};
pub(crate) use events::{check_roam_distance, heartbeat, raise};
pub use movement_sound::{
    FOOT_DOWN_SILENT_APPEARANCE, MOVEMENT_SOUND_QUIET_LEVEL, Rustle, build_foot_down_sound_key, movement_sound_gait,
    should_play_movement_sound,
};
pub use turn::party_byte;
pub(crate) use turn::{object_updates, refresh_party_byte, updates};

#[cfg(test)]
mod test_tick;
#[cfg(test)]
pub(crate) use test_tick::raise_update_events;
#[cfg(test)]
mod tests;

/// The creature's per-creature timers this module keeps (not saved: the exe's are the constructor's after a load).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpdateTimers {
    /// The heartbeat's accumulator in seconds (+0xC9C); the interval is `CreatureData::heartbeat` (+0xC98).
    pub heartbeat_s: f32,
    /// The creature's approach countdown (+0xCEC, +0xCF0), shared by melee and ranged walks.
    pub approach: crate::game::approach::Approach,
    /// The roam check's accumulator in milliseconds (+0xCE8) and whether the creature is beyond its radius and has been
    /// told so (+0xCE4).
    pub roam_ms: f32,
    pub roam_out: bool,
    /// The AMBIENT_CONTINUE clock in milliseconds (+0xC84, [`ambient()`]).
    pub ambient_ms: f32,
    /// The party byte (+0xC95, [`party_byte`]), as the statue block last made it.
    pub party_byte: bool,
    /// The hand items' stealth refresh is due (+0x7F8): set by `SetStealthEnabled`, cleared by
    /// [`crate::game::effects::hand_items::refresh_hand_item_stealth`].
    pub stealth_dirty: bool,
    /// The effects-dirty byte (+0xC3D): set by `MarkEffectsDirty` (0x0069EB30) as the effect list changes and by
    /// `InitMembers` (so a new creature starts with it set), cleared by [`refresh_pool_member_state`].
    pub effects_dirty: bool,
}

impl Default for UpdateTimers {
    fn default() -> Self {
        Self {
            heartbeat_s: 0.0,
            approach: Default::default(),
            roam_ms: 0.0,
            roam_out: false,
            ambient_ms: 0.0,
            party_byte: false,
            stealth_dirty: false,
            effects_dirty: true,
        }
    }
}
