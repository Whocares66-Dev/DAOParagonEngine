//! Weapon set selection, styles, and drawn state.

use super::CombatData;

/// Which hands `CCCombatData::SetWeaponsDrawn` (0x007C33D0) sets: 0 both, 1 the main hand, 2 the off hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawnHand {
    Both,
    Main,
    Off,
}

/// The weapon-set record the creature's hands make (+0x1C, a copy of one of the five `WeaponSetRecord` statics built at
/// start-up by 0x007C3410, callers 0x00AD2F20..0x00AD31A0): which combat trees it fights with, and whether a draw takes
/// one hand or both. Its id is the key the animation tables are read by.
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
    /// `CCCombatData::ChooseWeaponSetRecord` (0x007C3500) over the two hands, each as its bitm_base `Type` and whether
    /// it is two-handed: a two-handed melee main hand is TW; a one-handed one is OW with the off hand empty, WS with a
    /// shield, DW with another melee weapon; anything else, a main hand that is no melee weapon among them, none.
    pub fn choose(main: Option<(i32, bool)>, off: Option<(i32, bool)>) -> Self {
        match (main, off) {
            (Some((MELEE, true)), _) => Self::TwoHanded,
            (Some((MELEE, false)), None) => Self::OneWeapon,
            (Some((MELEE, false)), Some((SHIELD, _))) => Self::WeaponAndShield,
            (Some((MELEE, false)), Some((MELEE, _))) => Self::DualWield,
            _ => Self::None,
        }
    }

    /// Part of `CCCreature::RefreshWeaponStyleTrees` (0x006B8D40)
    /// ([`crate::animation::trees::refresh_weapon_style_trees`]): the record chosen for a creature of apr_base row
    /// `appearance` whose hands hold items of base items `main` and `off`: none where the appearance is no combat
    /// humanoid (the gate `ForScript_IsHumanoid` 0x006A25A0, `CAppearance::IsCombatHumanoid` 0x0069F030,
    /// case-sensitive: [`crate::animation::trees::AppearanceTrees::is_combat_humanoid`]), which leaves the record as it
    /// was; else [`Self::choose`] of each hand's bitm_base `Type` and whether its `EquippableSlots` is 1 (0x00A664C0).
    /// The one rule for the creature's update and for a figure built from a look before any creature holds the items.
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

    /// The record's combat tree and its overlay (`WeaponSetRecord` +0x4 and +0x20, given to its constructor
    /// 0x007C3410): empty for none, which leaves the main hand item's own trees.
    pub fn trees(self) -> (&'static str, &'static str) {
        match self {
            Self::None => ("", ""),
            Self::OneWeapon => ("OW.anb", "OWOverlay.anb"),
            Self::WeaponAndShield => ("WS.anb", "WSOverlay.anb"),
            Self::TwoHanded => ("TW.anb", "TWOverlay.anb"),
            Self::DualWield => ("DW.anb", "DWOverlay.anb"),
        }
    }

    /// The weapon style `SetWeaponSetRecord` (0x007C3600) derives from the record: OW and WS one-handed (0x007C3666),
    /// DW dual (0x007C3641), TW two-handed, none none (the `SETNZ`/`SUB 1`/`AND 3` at 0x007C364E..0x007C365E).
    pub fn style(self) -> WeaponStyle {
        match self {
            Self::OneWeapon | Self::WeaponAndShield => WeaponStyle::OneHanded,
            Self::DualWield => WeaponStyle::DualWield,
            Self::TwoHanded => WeaponStyle::TwoHanded,
            Self::None => WeaponStyle::None,
        }
    }

    /// Whether a draw readies both hands (`WeaponsDrawn` 0x007C34C0: WS and DW ask both bytes, the others the main
    /// hand's).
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

impl CombatData {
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

    /// `CCCombatData::WeaponsDrawn` (0x007C34C0), and so GetWeaponsUnsheathedStatus (160): by the weapon set, WS and DW
    /// are drawn when both hands are, the others (none among them) with the main hand.
    pub fn weapons_drawn(&self) -> bool {
        if self.weapon_set.draws_both_hands() {
            self.main_hand_drawn && self.off_hand_drawn
        } else {
            self.main_hand_drawn
        }
    }

    /// The template's `WeaponsDrawn` (+0x0A): the creature keeps its weapons out when it leaves combat, and the idle
    /// re-check brings its hands back to it.
    pub fn keeps_weapons_drawn(&self) -> bool {
        self.keeps_weapons_drawn
    }

    /// The template's `WeaponsDrawn` read at the creature's load (0x006C0AF0).
    pub fn set_keeps_weapons_drawn(&mut self, keeps: bool) {
        self.keeps_weapons_drawn = keeps;
    }

    /// The weapon set (+0x1C).
    pub fn weapon_set(&self) -> WeaponSet {
        self.weapon_set
    }

    /// `CCCombatData::SetWeaponSetRecord` (0x007C3600): the record kept, and with it the weapon style.
    pub fn set_weapon_set(&mut self, set: WeaponSet) {
        self.weapon_set = set;
    }

    /// The weapon style (+0x5C, `GetWeaponStyle` 0x006A3C30). The exe stores it beside the record; the one writer of
    /// both (`SetWeaponSetRecord` 0x007C3600) derives it from the record, so it is answered from the record here.
    pub fn weapon_style(&self) -> WeaponStyle {
        self.weapon_set.style()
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

    /// The weapon set record of a creature's hands is chosen only behind the combat-humanoid gate, read with its case,
    /// and then by each hand's Type and whether its EquippableSlots is 1; a figure built from a look takes the same
    /// rule. [`RefreshWeaponStyleTrees` 0x006B8D40: the gate `ForScript_IsHumanoid` 0x006A25A0 / `IsCombatHumanoid`
    /// 0x0069F030, `ChooseWeaponSetRecord` 0x007C3500]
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
