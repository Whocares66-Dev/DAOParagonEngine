//! A creature's combat record (`CCCombatData`, 0x78 bytes at `CCCreature` +0xC60): what it holds of a fight.
//!
//! Every creature has one from its making (`CCCreature::InitMembers` 0x006B4070 through the constructor 0x007C37A0):
//! out of combat, attacking nobody, its weapons sheathed, no weapon set, no times and no kept effects. It holds:
//! - the combat state the scripts set ([`CombatState`], +0x00), which only `SetCombatState` changes
//!   ([`crate::game::combat::combat_state`]);
//! - the attack target (+0x04): written when an attack or an ability begins, cleared when combat is left, when an
//!   ability of a party member out of combat ends, and when the target is gone or dead (`ClearTargetIfGone`
//!   0x007C3490);
//! - the two hands' drawn bytes (+0x08, +0x09), moved by the draw's and the sheathe's clip events, and the template's
//!   `WeaponsDrawn` byte (+0x0A), the stance it keeps out of combat;
//! - the threat table (+0x0C, [`ThreatTable`]);
//! - the weapon set its hands make ([`WeaponSet`], +0x1C) and the weapon style that follows from it (+0x5C);
//! - the two times the scripts give the swing or the shot under way (`SetAttackDuration` +0x64, `SetAimLoopDuration`
//!   +0x60), whole milliseconds, 0 for none, which every command's end zeroes;
//! - up to five damage effects the scripts handed over with `SetAttackResult`, kept until the impact takes them
//!   (+0x68).
//!
//! The record has no update of its own: the creature's update cools its threat and clears a target that is gone. A save
//! holds none of it but the template's byte, read again at the load (`CCCreature::ReadFields` 0x006C06F0). The scripts
//! and the remote control see its words as numbers ([`CombatData::words`]); the numbers are made only there.

use crate::ai::ai_slice;
use crate::game::combat::threat::ThreatTable;
use crate::game::effects::EffectData;

mod impact;
mod state;
mod weapons;

pub use impact::KEPT_IMPACT_EFFECTS;
pub use state::CombatState;
pub(crate) use state::clear_creatures_target_if_gone;
pub use weapons::{DrawnHand, WeaponSet, WeaponStyle};

/// The creature's combat record (`CCCombatData`); the module's head says what it holds and who writes it.
#[derive(Clone, Debug, Default, bevy_reflect::Reflect)]
pub struct CombatData {
    state: CombatState,
    attack_target: Option<u32>,
    main_hand_drawn: bool,
    off_hand_drawn: bool,
    keeps_weapons_drawn: bool,
    #[reflect(ignore)]
    threat: ThreatTable,
    #[reflect(ignore)]
    weapon_set: WeaponSet,
    aim_loop_ms: i32,
    attack_duration_ms: i32,
    #[reflect(ignore)]
    impact_effects: Vec<(i32, EffectData)>,
}

impl CombatData {
    /// The threat table (+0x0C).
    pub fn threat(&self) -> &ThreatTable {
        &self.threat
    }

    /// The threat table, for the scripts' changes and the update's cooling.
    pub fn threat_mut(&mut self) -> &mut ThreatTable {
        &mut self.threat
    }

    /// The scripts' attack time (+0x64, `SetAttackDuration`), whole milliseconds; 0 or less is none.
    pub fn attack_duration_ms(&self) -> i32 {
        self.attack_duration_ms
    }

    /// The scripts' aim wait (+0x60, `SetAimLoopDuration`), whole milliseconds; 0 or less is none.
    pub fn aim_loop_ms(&self) -> i32 {
        self.aim_loop_ms
    }

    /// `SetAttackDuration` (script command 0x161, handler 0x00659D30): the seconds given, as whole milliseconds
    /// (`FMUL` by the double 1000.0 at 0x00659D7B, `ftol` at 0x00659D81), stored at +0x64.
    pub fn set_attack_duration(&mut self, seconds: f32) {
        self.attack_duration_ms = whole_ms(seconds);
    }

    /// `SetAimLoopDuration` (script command 0x18A, the same handler): the seconds as whole milliseconds, at +0x60.
    pub fn set_aim_loop_duration(&mut self, seconds: f32) {
        self.aim_loop_ms = whole_ms(seconds);
    }

    /// What every command's end does to the record (`Commands::EndShared` 0x00746900, 0x00746A74-0x00746A85): both
    /// times zeroed. The kept effects stay: the impacts take them by id.
    pub fn end_command(&mut self) {
        self.attack_duration_ms = 0;
        self.aim_loop_ms = 0;
    }

    /// The record's words as numbers, by the names the remote control's object view gives them.
    pub fn words(&self) -> [(&'static str, i32); 6] {
        [
            ("combat_state", self.state.script_value()),
            ("drawn_main", i32::from(self.main_hand_drawn)),
            ("drawn_off", i32::from(self.off_hand_drawn)),
            ("weapons_drawn", i32::from(self.keeps_weapons_drawn)),
            ("weapon_record", self.weapon_set.id()),
            ("weapon_style", self.weapon_style().number()),
        ]
    }

    /// One of [`Self::words`] written by its name, as the remote control sets a creature's state for a trial: stored as
    /// it is, with no rule run. The weapon style follows the record and is not written. False for a name the record has
    /// not.
    pub fn set_word(&mut self, name: &str, value: i32) -> bool {
        match name {
            "combat_state" => self.state = CombatState::from_script(value),
            "drawn_main" => self.main_hand_drawn = value != 0,
            "drawn_off" => self.off_hand_drawn = value != 0,
            "weapons_drawn" => self.keeps_weapons_drawn = value != 0,
            "weapon_record" => self.weapon_set = WeaponSet::of_id(value),
            _ => return false,
        }
        true
    }
}

/// A script's seconds as the whole milliseconds the record keeps (0x00659D7B..0x00659D81).
fn whole_ms(seconds: f32) -> i32 {
    ai_slice::ms_of(seconds) as i32
}
