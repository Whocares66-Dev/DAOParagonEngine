//! Script combat state and attack target tracking.

use super::CombatData;
use crate::world::World;

/// The combat state as the scripts set it (`SetCombatState`, +0x00). A script may give any int and reads the same int
/// back (`GetCombatState` 0x0065DDD0); only 1 is "in combat" (`IsInCombat` 0x006A2580), and some tests ask only whether
/// it is not 0 (`UpdateThreatTable` 0x006AB620, the approach's `MoveUpdate` 0x007A9397).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CombatState {
    /// 0: out of combat, as every creature is made.
    #[default]
    Out,
    /// 1: in combat.
    InCombat,
    /// Any other int a script gave: not in combat, yet not 0.
    Other(i32),
}

impl CombatState {
    /// The state of the int a script gives.
    pub fn from_script(value: i32) -> Self {
        match value {
            0 => Self::Out,
            1 => Self::InCombat,
            other => Self::Other(other),
        }
    }

    /// The int a script reads back.
    pub fn script_value(self) -> i32 {
        match self {
            Self::Out => 0,
            Self::InCombat => 1,
            Self::Other(v) => v,
        }
    }

    /// `CCCreature::IsInCombat` (0x006A2580): the state is 1.
    pub fn is_in_combat(self) -> bool {
        self == Self::InCombat
    }

    /// The state is 0, the test `[[creature+0xC60]] == 0` the threat update and the approach make.
    pub fn is_out(self) -> bool {
        self == Self::Out
    }
}

impl CombatData {
    /// The combat state (+0x00).
    pub fn state(&self) -> CombatState {
        self.state
    }

    /// The combat state stored (`CCCreature::SetCombatState` 0x006AE0A0's write, before its enter or leave). Only that
    /// setter changes it in the game.
    pub fn set_state(&mut self, state: CombatState) {
        self.state = state;
    }

    /// The attack target (+0x04, `GetAttackTarget` 0x00655000, `[[creature+0xC60]+4]` at 0x00655063), none for -1.
    /// Nothing clears it at an attack's end: an enemy between two swings still has its target, which the AI's "being
    /// attacked by a melee attack" condition reads.
    pub fn attack_target(&self) -> Option<u32> {
        self.attack_target
    }

    /// The attack target written: an attack's start (`Commands::AttackStart` 0x00742FD0) and the leave of combat
    /// (none); an ability's start and end and the check for a gone target are the record's own operations below.
    pub fn set_attack_target(&mut self, target: Option<u32>) {
        self.attack_target = target;
    }

    /// An ability's start writes its target once its checks pass (`Commands::UseAbilityStart` 0x00743F50, the store at
    /// 0x00744204): `target`, except that a self-cast (`Some(user)`, the compare at 0x007441F8) keeps the previous
    /// attack target.
    ///
    /// Improvement over the exe (57cb3fd45): the exe writes -1 for a ground-targeted cast
    /// (CSCommandHandler.cpp:1007-1011); Paragon keeps the previous attack target for one (`None`, a directional or
    /// area spell like Flame Blast), so follow-up auto-targeted abilities do not lose the current combat target.
    /// Pinned by `the_start_writes_the_attack_target_unless_on_itself_or_ground` and
    /// `a_ground_cast_keeps_the_previous_attack_target`.
    pub fn ability_target_chosen(&mut self, user: u32, target: Option<u32>) {
        if let Some(target) = target
            && target != user
        {
            self.attack_target = Some(target);
        }
    }

    /// An ability's end (`Commands::UseAbilityEnd` 0x00746BA0, the store at 0x00746D32): a member of the party
    /// (`in_party`, the creature's byte +0xC95, `InPartyByte`) that is not in combat is left with no target; anyone
    /// else keeps it.
    pub fn ability_ended(&mut self, in_party: bool) {
        if in_party && !self.state.is_in_combat() {
            self.attack_target = None;
        }
    }

    /// `CCCombatData::ClearTargetIfGone` (0x007C3490): the target put back to none (the write of -1 at 0x007C34B2)
    /// where `gone` answers for it that no object answers to its id (`GetObjectById`, `JZ` at 0x007C34A4) or that
    /// object is dead (`ForScript_IsDead` answering 1). No target stays none.
    fn clear_target_if_gone(&mut self, gone: impl FnOnce(u32) -> bool) {
        if self.attack_target.is_some_and(gone) {
            self.attack_target = None;
        }
    }
}

/// A creature's update calls its record's `ClearTargetIfGone` (`CCCreature::Update` 0x006BE4B0, the CALL at 0x006BE805,
/// in its statue block: [`crate::frame`]): a target killed by an earlier creature's update this frame is cleared at
/// this one's. Whether the target is gone is the world's to answer. Anything not a creature has no record.
pub(crate) fn clear_creatures_target_if_gone(world: &mut World, creature: u32) {
    let Some(target) = world.creature(creature).and_then(|o| o.combat.attack_target()) else {
        return;
    };
    let gone = world.get(target).is_none() || world.is_dead(target);
    if let Some(o) = world.creature_mut(creature) {
        o.combat.clear_target_if_gone(|_| gone);
    }
}

/// [`clear_creatures_target_if_gone`] for every creature whose turn runs its statue block, in the pass's order: what a
/// test runs in place of the whole loop ([`crate::world_update`]).
#[cfg(test)]
pub(crate) fn clear_targets_if_gone(world: &mut World) {
    for id in world.update_order() {
        if crate::frame::turn_of(world, id).is_some_and(|t| t.statue_block) {
            clear_creatures_target_if_gone(world, id);
        }
    }
}
