//! A creature's combat record (`CCCombatData`, 0x78 bytes at `CCCreature` +0xC60): what it holds of a fight.
//!
//! Every creature has one from its making (`CCCreature::InitMembers` 0x006B4070 through the constructor 0x007C37A0): out of
//! combat, attacking nobody, its weapons sheathed, no weapon set, no times and no kept effects. It holds:
//! - the combat state the scripts set ([`CombatState`], +0x00), which only `SetCombatState` changes
//!   ([`crate::game::combat::combat_state`]);
//! - the attack target (+0x04): written when an attack or an ability begins, cleared when combat is left, when an ability of a
//!   party member out of combat ends, and when the target is gone or dead (`ClearTargetIfGone` 0x007C3490);
//! - the two hands' drawn bytes (+0x08, +0x09), moved by the draw's and the sheathe's clip events, and the template's
//!   `WeaponsDrawn` byte (+0x0A), the stance it keeps out of combat;
//! - the threat table (+0x0C, [`ThreatTable`]);
//! - the weapon set its hands make ([`WeaponSet`], +0x1C) and the weapon style that follows from it (+0x5C);
//! - the two times the scripts give the swing or the shot under way (`SetAttackDuration` +0x64, `SetAimLoopDuration` +0x60),
//!   whole milliseconds, 0 for none, which every command's end zeroes;
//! - up to five damage effects the scripts handed over with `SetAttackResult`, kept until the impact takes them (+0x68).
//!
//! The record has no update of its own: the creature's update cools its threat and clears a target that is gone. A save
//! holds none of it but the template's byte, read again at the load (`CCCreature::ReadFields` 0x006C06F0). The scripts and
//! the remote control see its words as numbers ([`CombatData::words`]); the numbers are made only there.

use crate::ai::ai_slice;
use crate::game::combat::threat::ThreatTable;
use crate::game::effects::EffectData;
use crate::world::World;

/// How many impact effects the record keeps: `CCCombatData::StoreImpactEffect` (0x007C3840) drops the oldest once a push
/// leaves more than 5.
pub const KEPT_IMPACT_EFFECTS: usize = 5;

/// The combat state as the scripts set it (`SetCombatState`, +0x00). A script may give any int and reads the same int back
/// (`GetCombatState` 0x0065DDD0); only 1 is "in combat" (`IsInCombat` 0x006A2580), and some tests ask only whether it is
/// not 0 (`UpdateThreatTable` 0x006AB620, the approach's `MoveUpdate` 0x007A9397).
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

/// Which hands `CCCombatData::SetWeaponsDrawn` (0x007C33D0) sets: 0 both, 1 the main hand, 2 the off hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawnHand {
    Both,
    Main,
    Off,
}

/// The weapon-set record the creature's hands make (+0x1C, a copy of one of the five `WeaponSetRecord` statics built at
/// start-up by 0x007C3410, callers 0x00AD2F20..0x00AD31A0): which combat trees it fights with, and whether a draw takes one
/// hand or both. Its id is the key the animation tables are read by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeaponSet {
    /// `s_weaponSetNone` (0x00C38C04), id -1: no melee weapon in the main hand, and what the constructor leaves.
    #[default]
    None,
    /// `s_weaponSetOW` (0x00C38C40), id 0: one melee weapon, the off hand empty.
    OneWeapon,
    /// `s_weaponSetWS` (0x00C38C7C), id 1: a melee weapon and a shield.
    WeaponAndShield,
    /// `s_weaponSetTW` (0x00C38CB8), id 2: a two-handed melee weapon.
    TwoHanded,
    /// `s_weaponSetDW` (0x00C38CF4), id 3: a melee weapon in each hand.
    DualWield,
}

/// The bitm_base `Type` of a melee weapon (the chooser's test of each hand, 0x007C3500).
const MELEE: i32 = 2;
/// The bitm_base `Type` of a shield.
const SHIELD: i32 = 3;

impl WeaponSet {
    /// `CCCombatData::ChooseWeaponSetRecord` (0x007C3500) over the two hands, each as its bitm_base `Type` and whether it is
    /// two-handed: a two-handed melee main hand is TW; a one-handed one is OW with the off hand empty, WS with a shield, DW
    /// with another melee weapon; anything else, a main hand that is no melee weapon among them, none.
    pub fn choose(main: Option<(i32, bool)>, off: Option<(i32, bool)>) -> Self {
        match (main, off) {
            (Some((MELEE, true)), _) => Self::TwoHanded,
            (Some((MELEE, false)), None) => Self::OneWeapon,
            (Some((MELEE, false)), Some((SHIELD, _))) => Self::WeaponAndShield,
            (Some((MELEE, false)), Some((MELEE, _))) => Self::DualWield,
            _ => Self::None,
        }
    }

    /// `CCCreature::RefreshWeaponStyleTrees` (0x006B8D40)'s choice for a creature of apr_base row `appearance` whose hands
    /// hold items of base items `main` and `off`: none where the appearance is no combat humanoid (the gate
    /// `ForScript_IsHumanoid` 0x006A25A0, `CAppearance::IsCombatHumanoid` 0x0069F030, case-sensitive:
    /// [`crate::animation::trees::AppearanceTrees::is_combat_humanoid`]), which leaves the record as it was; else
    /// [`Self::choose`] of each hand's bitm_base `Type` and whether its `EquippableSlots` is 1 (0x00A664C0). The one rule for
    /// the creature's update and for a figure built from a look before any creature holds the items.
    pub fn of_hands(
        data: &dyn crate::world::game::Data,
        appearance: i32,
        main: Option<i32>,
        off: Option<i32>,
    ) -> Option<Self> {
        if !crate::animation::trees::AppearanceTrees::of(data, appearance).is_combat_humanoid() {
            return None;
        }
        let hand = |base: i32| {
            (
                crate::tables::bitm_base::type_(data, base),
                crate::tables::bitm_base::equippable_slots(data, base) == 1,
            )
        };
        Some(Self::choose(main.map(hand), off.map(hand)))
    }

    /// The record's id (`WeaponSetRecord` +0), the key the animation tables are read by.
    pub fn id(self) -> i32 {
        match self {
            Self::None => -1,
            Self::OneWeapon => 0,
            Self::WeaponAndShield => 1,
            Self::TwoHanded => 2,
            Self::DualWield => 3,
        }
    }

    /// The record of an id; any id no static has is none.
    pub fn of_id(id: i32) -> Self {
        match id {
            0 => Self::OneWeapon,
            1 => Self::WeaponAndShield,
            2 => Self::TwoHanded,
            3 => Self::DualWield,
            _ => Self::None,
        }
    }

    /// The record's combat tree and its overlay (`WeaponSetRecord` +0x4 and +0x20, given to its constructor 0x007C3410): empty
    /// for none, which leaves the main hand item's own trees.
    pub fn trees(self) -> (&'static str, &'static str) {
        match self {
            Self::None => ("", ""),
            Self::OneWeapon => ("OW.anb", "OWOverlay.anb"),
            Self::WeaponAndShield => ("WS.anb", "WSOverlay.anb"),
            Self::TwoHanded => ("TW.anb", "TWOverlay.anb"),
            Self::DualWield => ("DW.anb", "DWOverlay.anb"),
        }
    }

    /// The weapon style `SetWeaponSetRecord` (0x007C3600) derives from the record: OW and WS one-handed (0x007C3666), DW dual
    /// (0x007C3641), TW two-handed, none none (the `SETNZ`/`SUB 1`/`AND 3` at 0x007C364E..0x007C365E).
    pub fn style(self) -> WeaponStyle {
        match self {
            Self::OneWeapon | Self::WeaponAndShield => WeaponStyle::OneHanded,
            Self::DualWield => WeaponStyle::DualWield,
            Self::TwoHanded => WeaponStyle::TwoHanded,
            Self::None => WeaponStyle::None,
        }
    }

    /// Whether a draw readies both hands (`WeaponsDrawn` 0x007C34C0: WS and DW ask both bytes, the others the main hand's).
    fn draws_both_hands(self) -> bool {
        matches!(self, Self::WeaponAndShield | Self::DualWield)
    }
}

/// How a creature wields its weapons in a fight (+0x5C, `CCCreature::GetWeaponStyle` 0x006A3C30), made from its
/// [`WeaponSet`]. `GetWeaponStyle` (script command 354) and the deathblow's table 102 read it as its number.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeaponStyle {
    /// 0: no melee weapon set.
    #[default]
    None,
    /// 1: one weapon, with or without a shield.
    OneHanded,
    /// 2: a weapon in each hand; the swing's clip is keyed by the hands that struck (`GetSwingResults` 0x006A40D0).
    DualWield,
    /// 3: a two-handed weapon.
    TwoHanded,
}

impl WeaponStyle {
    /// The number a script and the animation tables read.
    pub fn number(self) -> i32 {
        match self {
            Self::None => 0,
            Self::OneHanded => 1,
            Self::DualWield => 2,
            Self::TwoHanded => 3,
        }
    }

    /// The style of a number; any other number is none.
    pub fn of_number(n: i32) -> Self {
        match n {
            1 => Self::OneHanded,
            2 => Self::DualWield,
            3 => Self::TwoHanded,
            _ => Self::None,
        }
    }
}

/// The creature's combat record (`CCCombatData`); the module's head says what it holds and who writes it.
#[derive(Clone, Debug, Default)]
pub struct CombatData {
    state: CombatState,
    attack_target: Option<u32>,
    main_hand_drawn: bool,
    off_hand_drawn: bool,
    keeps_weapons_drawn: bool,
    threat: ThreatTable,
    weapon_set: WeaponSet,
    aim_loop_ms: i32,
    attack_duration_ms: i32,
    impact_effects: Vec<(i32, EffectData)>,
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

    /// `CCCreature::IsInCombat` (0x006A2580).
    pub fn is_in_combat(&self) -> bool {
        self.state.is_in_combat()
    }

    /// The attack target (+0x04, `GetAttackTarget` 0x00655000, `[[creature+0xC60]+4]` at 0x00655063), none for -1. Nothing
    /// clears it at an attack's end: an enemy between two swings still has its target, which the AI's "being attacked by a
    /// melee attack" condition reads.
    pub fn attack_target(&self) -> Option<u32> {
        self.attack_target
    }

    /// The attack target written: an attack's start (`Commands::AttackStart` 0x00742FD0) and the leave of combat (none);
    /// an ability's start and end and the check for a gone target are the record's own operations below.
    pub fn set_attack_target(&mut self, target: Option<u32>) {
        self.attack_target = target;
    }

    /// An ability's start writes its target once its checks pass (`Commands::UseAbilityStart` 0x00743F50, the store at
    /// 0x00744204): `target`, none for the ground or for an id no object answers to (-1 at 0x007441CC), except that
    /// a use by `user` on itself keeps the old target (the compare at 0x007441F8).
    pub fn ability_target_chosen(&mut self, user: u32, target: Option<u32>) {
        if target != Some(user) {
            self.attack_target = target;
        }
    }

    /// An ability's end (`Commands::UseAbilityEnd` 0x00746BA0, the store at 0x00746D32): a member of the party (`in_party`,
    /// the creature's byte +0xC95, `InPartyByte`) that is not in combat is left with no target; anyone else keeps it.
    pub fn ability_ended(&mut self, in_party: bool) {
        if in_party && !self.is_in_combat() {
            self.attack_target = None;
        }
    }

    /// `CCCombatData::ClearTargetIfGone` (0x007C3490): the target put back to none (the write of -1 at 0x007C34B2) where
    /// `gone` answers for it that no object answers to its id (`GetObjectById`, `JZ` at 0x007C34A4) or that object is
    /// dead (`ForScript_IsDead` answering 1). No target stays none.
    pub fn clear_target_if_gone(&mut self, gone: impl FnOnce(u32) -> bool) {
        if self.attack_target.is_some_and(gone) {
            self.attack_target = None;
        }
    }

    /// `CCCombatData::SetWeaponsDrawn` (0x007C33D0): the drawn byte of the hand, or of both, set.
    pub fn set_weapons_drawn(&mut self, drawn: bool, which: DrawnHand) {
        if matches!(which, DrawnHand::Both | DrawnHand::Main) {
            self.main_hand_drawn = drawn;
        }
        if matches!(which, DrawnHand::Both | DrawnHand::Off) {
            self.off_hand_drawn = drawn;
        }
    }

    /// The main hand's drawn byte (+0x08).
    pub fn main_hand_drawn(&self) -> bool {
        self.main_hand_drawn
    }

    /// The off hand's drawn byte (+0x09).
    pub fn off_hand_drawn(&self) -> bool {
        self.off_hand_drawn
    }

    /// `CCCombatData::WeaponsDrawn` (0x007C34C0), and so GetWeaponsUnsheathedStatus (160): by the weapon set, WS and DW are
    /// drawn when both hands are, the others (none among them) with the main hand.
    pub fn weapons_drawn(&self) -> bool {
        if self.weapon_set.draws_both_hands() {
            self.main_hand_drawn && self.off_hand_drawn
        } else {
            self.main_hand_drawn
        }
    }

    /// The template's `WeaponsDrawn` (+0x0A): the creature keeps its weapons out when it leaves combat, and the idle re-check
    /// brings its hands back to it.
    pub fn keeps_weapons_drawn(&self) -> bool {
        self.keeps_weapons_drawn
    }

    /// The template's `WeaponsDrawn` read at the creature's load (0x006C0AF0).
    pub fn set_keeps_weapons_drawn(&mut self, keeps: bool) {
        self.keeps_weapons_drawn = keeps;
    }

    /// The threat table (+0x0C).
    pub fn threat(&self) -> &ThreatTable {
        &self.threat
    }

    /// The threat table, for the scripts' changes and the update's cooling.
    pub fn threat_mut(&mut self) -> &mut ThreatTable {
        &mut self.threat
    }

    /// The weapon set (+0x1C).
    pub fn weapon_set(&self) -> WeaponSet {
        self.weapon_set
    }

    /// `CCCombatData::SetWeaponSetRecord` (0x007C3600): the record kept, and with it the weapon style.
    pub fn set_weapon_set(&mut self, set: WeaponSet) {
        self.weapon_set = set;
    }

    /// The weapon style (+0x5C, `GetWeaponStyle` 0x006A3C30). The exe stores it beside the record; the one writer of both
    /// (`SetWeaponSetRecord` 0x007C3600) derives it from the record, so it is answered from the record here.
    pub fn weapon_style(&self) -> WeaponStyle {
        self.weapon_set.style()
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

    /// What every command's end does to the record (`Commands::EndShared` 0x00746900, 0x00746A74-0x00746A85): both times
    /// zeroed. The kept effects stay: the impacts take them by id.
    pub fn end_command(&mut self) {
        self.attack_duration_ms = 0;
        self.aim_loop_ms = 0;
    }

    /// `CCCombatData::StoreImpactEffect` (0x007C3840): a copy of the effect `SetAttackResult` was given, kept by its id; the
    /// oldest goes once that makes more than [`KEPT_IMPACT_EFFECTS`].
    pub fn store_impact_effect(&mut self, effect: EffectData) {
        self.impact_effects.push((effect.id, effect));
        if self.impact_effects.len() > KEPT_IMPACT_EFFECTS {
            self.impact_effects.remove(0);
        }
    }

    /// GetAttackImpactDamageEffect's take (`ForScript_GetAttackImpactDamageEffect` 0x007C3770): the first kept effect of the id
    /// (`FindImpactEffect` 0x007C36E0, walking up from the oldest) removed and handed over; none where none is kept.
    pub fn take_impact_effect(&mut self, id: i32) -> Option<EffectData> {
        let at = self.impact_effects.iter().position(|(i, _)| *i == id)?;
        Some(self.impact_effects.remove(at).1)
    }

    /// The kept impact effects, the oldest first.
    pub fn impact_effects(&self) -> impl Iterator<Item = &EffectData> {
        self.impact_effects.iter().map(|(_, e)| e)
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

    /// One of [`Self::words`] written by its name, as the remote control sets a creature's state for a trial: stored as it is,
    /// with no rule run. The weapon style follows the record and is not written. False for a name the record has not.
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

/// A creature's update calls its record's `ClearTargetIfGone` (`CCCreature::Update` 0x006BE4B0, the CALL at 0x006BE805,
/// in its statue block: [`crate::frame`]): a target killed by an earlier creature's update this frame is cleared at this
/// one's. Whether the target is gone is the world's to answer, so the record is taken out of its creature while it asks
/// and put back after. Anything not a creature has no record.
pub(crate) fn clear_creatures_target_if_gone(world: &mut World, creature: u32) {
    let Some(o) = world.creature_mut(creature) else {
        return;
    };
    let mut record = std::mem::take(&mut o.combat);
    record.clear_target_if_gone(|t| world.get(t).is_none() || world.is_dead(t));
    if let Some(o) = world.creature_mut(creature) {
        o.combat = record;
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

#[cfg(test)]
mod weapon_set_tests {
    use super::WeaponSet;
    use crate::test_support::TableRows;

    /// Fixture: the apr_base rows of a combat humanoid, of one whose tree names it in capitals, and of a beast.
    const HUMANOID: i32 = 1;
    const CAPITALS: i32 = 2;
    const BEAST: i32 = 3;
    /// Fixture: bitm_base rows of a one-handed sword, a two-handed sword, a shield and a bow.
    const SWORD: i32 = 10;
    const GREATSWORD: i32 = 11;
    const SHIELD_ITEM: i32 = 12;
    const BOW: i32 = 13;

    fn tables() -> TableRows {
        let bitm = crate::tables::bitm_base::ID;
        TableRows::default()
            .text(crate::TABLE_APPEARANCE, "CombatModelTree", HUMANOID, "combat_humanoid")
            .text(crate::TABLE_APPEARANCE, "CombatModelTree", CAPITALS, "Combat_Humanoid")
            .text(crate::TABLE_APPEARANCE, "CombatModelTree", BEAST, "c_wolf_combat")
            .int(bitm, "Type", SWORD, MELEE)
            .int(bitm, "EquippableSlots", SWORD, 3)
            .int(bitm, "Type", GREATSWORD, MELEE)
            .int(bitm, "EquippableSlots", GREATSWORD, 1)
            .int(bitm, "Type", SHIELD_ITEM, SHIELD)
            .int(bitm, "Type", BOW, 5)
    }

    /// The bitm_base `Type` of a melee weapon and of a shield (`ChooseWeaponSetRecord` 0x007C3500).
    const MELEE: i32 = 2;
    const SHIELD: i32 = 3;

    /// The weapon set record of a creature's hands is chosen only behind the combat-humanoid gate, read with its case, and
    /// then by each hand's Type and whether its EquippableSlots is 1; a figure built from a look takes the same rule.
    /// [`RefreshWeaponStyleTrees` 0x006B8D40: the gate `ForScript_IsHumanoid` 0x006A25A0 / `IsCombatHumanoid` 0x0069F030,
    /// `ChooseWeaponSetRecord` 0x007C3500]
    #[test]
    fn a_weapon_set_is_chosen_by_the_hands_behind_the_humanoid_gate() {
        let t = tables();
        #[rustfmt::skip]
        let cases = [
            ("a beast keeps what it had", BEAST, Some(SWORD), None, None),
            ("the gate reads with its case", CAPITALS, Some(SWORD), None, None),
            ("one sword", HUMANOID, Some(SWORD), None, Some(WeaponSet::OneWeapon)),
            ("sword and shield", HUMANOID, Some(SWORD), Some(SHIELD_ITEM), Some(WeaponSet::WeaponAndShield)),
            ("two swords", HUMANOID, Some(SWORD), Some(SWORD), Some(WeaponSet::DualWield)),
            ("a two-handed sword", HUMANOID, Some(GREATSWORD), Some(SHIELD_ITEM), Some(WeaponSet::TwoHanded)),
            ("a bow", HUMANOID, Some(BOW), None, Some(WeaponSet::None)),
            ("empty hands", HUMANOID, None, None, Some(WeaponSet::None)),
        ];
        for (case, appearance, main, off, want) in cases {
            assert_eq!(WeaponSet::of_hands(&t, appearance, main, off), want, "{case}");
        }
    }
}
