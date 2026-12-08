//! The sync-align record of a creature in a synchronised animation (a paired kill, a held-and-thrown pair): the exe's
//! `SyncAlign` (creature +0x744, ctor 0x007C1550; its record at creature +0x750, 0x18 bytes). The record names the
//! partner the creature is bound to and the rate at which the creature's root is walked to its goal against the
//! partner. This is the record's state machine and the step toward the goal, with no engine in it: the host (the
//! creature, its animation set, the partner's record) is passed in or told what to do through [`RateEffects`].
//!
//! The world's side is [`World`](crate::world::World)'s `sync_*` methods: who binds a creature to a partner
//! (`DeathblowStart` 0x00745E10, the sync effect's `ExecuteEffect` 0x007AB186), who attaches the record and sets the
//! rate (the clips' attach-point events, 0x0069E5B0), who lets it go (a command's start 0x006A00B0, a play 0x006AA7E0,
//! `SetActive` 0x006B5D90, SETPOSITION 0x006554B0, the jumps 0x007A3C80 and 0x007A4100, the corpse's decay 0x006BC670),
//! who reverses it (the deathblow's end 0x00747360, `PlayAnimationEnd` 0x00746E80) and how `ApplyRootMotion`
//! (0x006A3150) walks the root by it ([`World::sync_root_pose`](crate::world::World::sync_root_pose)).
//!
//! Read: 0x007C1550, 0x007C1570, 0x007C15C0, 0x007C1600, 0x007C1690, 0x007C1880, 0x007C1A30, 0x007C1AA0, 0x007C1B20,
//! 0x007C1EA0, 0x0069F810, 0x0069F840 (ghidra-dao, 2026-11-05), with `UpdateRecord` 0x007C17C0 and `RefreshWithPartner`
//! 0x007C1A60 (DAOLib's reconciled reading) left to the host, which owns the creatures they look up. `AdjustRootMotion`
//! 0x007C1B70 is [`SyncAlign::adjust_root_motion`], ported from its disassembly (the decompilation aliases its
//! arguments). `UpdateRecord` 0x007C17C0 is [`SyncAlign::update_record`]: its two lookups (the bound creature's
//! animation object's slot 0x7C and the owner's "root" node) are the animation set's and the model's, so they are
//! passed in as closures, and the host hands in the two nodes' posed places. `SetDwarfOffsetFromTable` 0x007C1600 hands
//! `SetDwarfOffset` the float its table's getter (vtable +0x24) read for the column 0xE639A8C5: the getter writes it
//! through a pointer to a local (ESP+0x14) that was initialised to 1.0 (`FLD1` at 0x007C1642, `FSTP [ESP+0x14]`, the
//! preset 0x007C1647, the pointer pushed at 0x007C164F); the value is reloaded at 0x007C1668, compared with 1e-6 and
//! pushed at 0x007C167A. The decompiler showed that out-argument as a return-address alias.

mod motion;
mod record;
mod world;

pub use motion::{GOAL_RADIUS, NodePlace, SyncMove};
pub use record::{REVERSE_RATE, RateEffects, Record, SyncAlign};
pub use world::{
    ATTACKER_ATTACH_EVENT, HOOK_ID, ROOT_NODE, SyncRequest, VICTIM_ATTACH_EVENT, after_play, are_both_rates_stopped,
    attach_record, on_attach_point_event, on_command_started, refresh_with_partner, reverse_if_positive, set_rate,
    stop_partner_rate, update_record,
};

/// `1e-6`: the exe's "not zero" for a rate (the constant at 0x00B21F4C).
const EPS: f32 = 1e-6;

#[cfg(test)]
mod tests;
