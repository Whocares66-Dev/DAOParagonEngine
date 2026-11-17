//! What an ability's passive adds to its creature's properties.
//!
//! An ability may name a passive (abi_base `Passive_ID`, a row of passive_abilities): up to three properties, each with
//! an amount added to its modifier while the creature holds the ability. A passive may be conditional: it counts only
//! while the creature wields its weapons in one of the styles the row names (dual weapons, for Dual-Weapon Finesse).
//! Nothing records what a passive added; taking it off reads the row again (`ApplyPassive` 0x0071B600).
//!
//! When a passive goes on and comes off, in order:
//! 1. an ability given goes on for the weapon style the stats stand at ([`super::giving`]; not while a save is read);
//! 2. an ability taken comes off for that style;
//! 3. an item equipped or unequipped works the style out from the hands; only when it changed, every held ability's
//!    passive comes off for the old style and goes on for the new, one ability at a time, talents first
//!    ([`Functions::reapply_passives_for_weapons`]);
//! 4. a save writes the properties with every passive off for the style and on for no style, so the save holds the
//!    unconditional passives and none of the conditional ones ([`saved_properties`]); the live creature is left as it was.
//!
//! After a save's load the properties are the saved ones and the style no style ([`properties_loaded`]): the first
//! equip that gives a style puts the conditional passives back.

use crate::game::abilities::held::AbilityType;
use crate::game::combat::HEALTH;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::{CURRENT, MODIFIER, TOTAL};
use crate::world::state::object::{Object, ObjectType};

/// passive_abilities among the rules tables (0x75).
const TABLE_PASSIVES: i32 = 117;

/// How a creature wields its weapons, for the conditional passives (`GetWeaponStyleCondition` 0x0071A0C0); a script and
/// a row of passive_abilities see the bit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WeaponStyle {
    /// 1: one melee weapon, the off hand empty.
    OneWeapon,
    /// 2: a melee weapon and a shield.
    WeaponAndShield,
    /// 4: a two-handed melee weapon.
    TwoHanded,
    /// 8: a melee weapon in each hand.
    DualWeapons,
    /// 16: a ranged weapon or a staff.
    RangedOrStaff,
    /// 0xFF: none of these, and the stats' own until the first equip (the constructor's, 0x0071EA8F).
    #[default]
    NoStyle,
}

impl WeaponStyle {
    /// The style of the hands by their items' bitm_base `Type` (0 an empty hand; 2 melee, 3 shield, 5 staff, 6 ranged)
    /// and whether the main hand's is two-handed (0x0071A0C0).
    pub fn of_hands(main: i32, off: i32, two_handed: bool) -> Self {
        match (main, off) {
            (5 | 6, _) => Self::RangedOrStaff,
            (2, 0) if two_handed => Self::TwoHanded,
            (2, 0) => Self::OneWeapon,
            (2, 3) => Self::WeaponAndShield,
            (2, 2) => Self::DualWeapons,
            _ => Self::NoStyle,
        }
    }

    /// The bit a conditional row names this style by; none for no style, which no row names.
    pub fn bit(self) -> Option<i32> {
        match self {
            Self::OneWeapon => Some(1),
            Self::WeaponAndShield => Some(2),
            Self::TwoHanded => Some(4),
            Self::DualWeapons => Some(8),
            Self::RangedOrStaff => Some(16),
            Self::NoStyle => None,
        }
    }
}

/// Whether a passive goes on or comes off (`ApplyPassive`'s third argument).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    On,
    Off,
}

/// What an ability's passive adds while its creature wields its weapons in `style`: each property and its amount, in
/// the row's order (0x0071B600). No `Passive_ID`, or a row with none, adds nothing. A conditional row adds only for a
/// style whose bit it has (the jump table at 0x0071B6CD). The pairs Prop1/Modifier1 to Prop3/Modifier3 are read in turn
/// and the walk ends at the first Prop of 0 or the first Modifier the row lacks (0x0071B8FB); an amount of 0 changes
/// nothing and is left out.
pub fn passive_of(data: &dyn Data, ability: i32, style: WeaponStyle) -> Vec<(i32, f32)> {
    let row = data
        .m2da_int(crate::TABLE_ABILITIES, "Passive_ID", ability, "")
        .unwrap_or(0);
    if row <= 0 {
        return Vec::new();
    }
    let conditional = data.m2da_int(TABLE_PASSIVES, "Conditional", row, "").unwrap_or(0);
    if conditional != 0 && style.bit().is_none_or(|bit| conditional & bit == 0) {
        return Vec::new();
    }
    let mut pairs = Vec::new();
    for n in 1..=3 {
        let Some(property) = data
            .m2da_int(TABLE_PASSIVES, &format!("Prop{n}"), row, "")
            .filter(|p| *p != 0)
        else {
            break;
        };
        let Some(amount) = data.m2da_float(TABLE_PASSIVES, &format!("Modifier{n}"), row, "") else {
            break;
        };
        if amount != 0.0 {
            pairs.push((property, amount));
        }
    }
    pairs
}

/// Whether a health passive put on raises the current with it: the property is health, the maximum (health's total,
/// truncated: `CCCreature::GetMaxHealth` 0x006AB530) moved with the pair, and the current after the add, truncated, is
/// the maximum from before it (0x0071B873..0x0071B897). So a creature at full health stays full.
fn tops_up(property: i32, max_before: i32, max_after: i32, current_after: i32) -> bool {
    property == HEALTH && max_before != max_after && current_after == max_before
}

impl Functions<'_> {
    /// An ability's passive put on or taken off for `style` (`CCCreatureStats::ApplyPassive` 0x0071B600): each pair in
    /// turn added to (or taken from) its property's modifier with the stats' notifying add (`AddModifier` 0x0071B2D0,
    /// flag 1: a health taken to 0 kills), and, putting on, health's current raised by the pair's amount where
    /// [`tops_up`] holds. Each pair is finished, top-up and all, before the next.
    pub(crate) fn apply_passive(&mut self, creature: u32, ability: i32, style: WeaponStyle, direction: Direction) {
        let Some(data) = self.data else { return };
        let sign = match direction {
            Direction::On => 1.0,
            Direction::Off => -1.0,
        };
        let max_health = |f: &mut Self| f.property(creature, HEALTH, TOTAL).map_or(-1, |t| t as i32);
        for (property, amount) in passive_of(data, ability, style) {
            let max_before = max_health(self);
            self.update_property_flagged(creature, property, MODIFIER, amount * sign, true);
            let current_after = self.property(creature, property, CURRENT).map_or(0, |c| c as i32);
            if direction == Direction::On && tops_up(property, max_before, max_health(self), current_after) {
                self.update_property(creature, property, CURRENT, amount);
            }
        }
    }

    /// The style of a creature's hands now (`GetWeaponStyleCondition` 0x0071A0C0); no style for anything but a creature.
    pub(crate) fn weapon_style_of_hands(&self, creature: u32) -> WeaponStyle {
        if !self.world.get(creature).is_some_and(|o| o.kind == ObjectType::Creature) {
            return WeaponStyle::NoStyle;
        }
        let (main, off, two_handed) = crate::game::items::hand_types(self.world, self.data, creature);
        WeaponStyle::of_hands(main, off, two_handed)
    }

    /// An item equipped or unequipped (`ReapplyPassivesForCondition` 0x0071B970, from `OnItemEquipped` 0x006C16E0 and
    /// `OnItemUnequipped` 0x006C19F0): where the hands' style changed, each held ability, talents, spells, skills, item
    /// abilities in turn, has its passive taken off for the old style and put on for the new before the next; then the
    /// new style is kept. No other moment looks at the style.
    pub(crate) fn reapply_passives_for_weapons(&mut self, creature: u32) {
        let style = self.weapon_style_of_hands(creature);
        let Some(o) = self.world.get(creature).filter(|o| o.kind == ObjectType::Creature) else {
            return;
        };
        let held = o.abilities.weapon_style();
        if held == style {
            return;
        }
        let abilities: Vec<i32> = AbilityType::ALL
            .into_iter()
            .flat_map(|kind| o.abilities.of_type(kind).to_vec())
            .collect();
        for ability in abilities {
            self.apply_passive(creature, ability, held, Direction::Off);
            self.apply_passive(creature, ability, style, Direction::On);
        }
        if let Some(o) = self.world.get_mut(creature) {
            o.abilities.style = style;
        }
    }
}

/// The creature as `CCCreatureStats::SaveToStruct` (0x0071BA40) writes its properties: every held ability's passive
/// taken off for the style it stands at and put on for no style (0x0071BB0D, 0x0071BB3D), so the modifiers written hold
/// the unconditional passives and none of the conditional ones, and the currents are as those changes leave them (a
/// health one passive short of full written full, by the top-up). The engine puts everything back after the write; here
/// the live creature is not touched and a copy is answered. No tables, no change.
pub fn saved_properties(world: &World, data: Option<&dyn Data>, o: &Object) -> Object {
    let mut saved = o.clone();
    let Some(data) = data else { return saved };
    let rows = world.property_rows.clone().unwrap_or_default();
    let get = |x: &Object, p: i32, kind: i32| crate::world::properties::get(&rows, x, p, kind);
    let style = o.abilities.weapon_style();
    for &ability in o.abilities.iter() {
        for (property, amount) in passive_of(data, ability, style) {
            crate::world::properties::update(&rows, &mut saved, property, MODIFIER, -amount);
        }
        for (property, amount) in passive_of(data, ability, WeaponStyle::NoStyle) {
            let max_before = get(&saved, HEALTH, TOTAL) as i32;
            crate::world::properties::update(&rows, &mut saved, property, MODIFIER, amount);
            let current_after = get(&saved, property, CURRENT) as i32;
            if tops_up(property, max_before, get(&saved, HEALTH, TOTAL) as i32, current_after) {
                crate::world::properties::update(&rows, &mut saved, property, CURRENT, amount);
            }
        }
    }
    saved
}

/// A creature whose properties a save has just restored: its stats read as new ones are, the style no style. The saved
/// modifiers hold the unconditional passives only ([`saved_properties`]); the restored equipment's on-equip, which works
/// the style out again ([`Functions::reapply_passives_for_weapons`]), puts the conditional ones on. The exe's creature is
/// made for the load and its stats are the constructor's (0x0071EA8F); Paragon's was made from its template first, and
/// its template's equipment may have set a style.
pub fn properties_loaded(world: &mut World, creature: u32) {
    if let Some(o) = world.get_mut(creature) {
        o.abilities.style = WeaponStyle::NoStyle;
    }
}

#[cfg(test)]
mod tests {
    use super::{WeaponStyle, saved_properties};
    use crate::game::combat::HEALTH;
    use crate::math::Vec3;
    use crate::test_support::TableRows;
    use crate::world::World;
    use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL, get, set};
    use crate::world::state::object::ObjectType;

    /// `GetWeaponStyleCondition` (0x0071A0C0): the hands' types to the style, a case a row.
    #[test]
    fn the_hands_give_the_style() {
        for (main, off, two_handed, style) in [
            (6, 0, false, WeaponStyle::RangedOrStaff),
            (5, 3, false, WeaponStyle::RangedOrStaff),
            (2, 0, true, WeaponStyle::TwoHanded),
            (2, 0, false, WeaponStyle::OneWeapon),
            (2, 3, false, WeaponStyle::WeaponAndShield),
            (2, 2, false, WeaponStyle::DualWeapons),
            (0, 2, false, WeaponStyle::NoStyle),
            (3, 0, false, WeaponStyle::NoStyle),
        ] {
            assert_eq!(
                WeaponStyle::of_hands(main, off, two_handed),
                style,
                "{main} {off} {two_handed}"
            );
        }
    }

    /// The save's swap (0x0071BA40): a passive taken off clamps a depletable's current to the lower total, and a health
    /// passive put back on at full raises it with its maximum, so a creature one passive short of full before the swap is
    /// written full; the creature itself is not changed.
    #[test]
    fn the_saves_swap_clamps_and_tops_up_as_the_passives_move() {
        let rows = TableRows::default()
            .int(crate::TABLE_ABILITIES, "Passive_ID", 1, 1)
            .int(117, "Conditional", 1, 0)
            .int(117, "Prop1", 1, HEALTH)
            .float(117, "Modifier1", 1, 20.0)
            .int(crate::TABLE_ABILITIES, "Passive_ID", 2, 2)
            .int(117, "Conditional", 2, 8)
            .int(117, "Prop1", 2, 8)
            .float(117, "Modifier1", 2, 10.0);
        let mut w = World::default();
        let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
        let r = crate::world::properties::Rows::new();
        let o = w.get_mut(c).unwrap();
        o.abilities.give(crate::game::abilities::held::AbilityType::Talent, 1);
        o.abilities.give(crate::game::abilities::held::AbilityType::Talent, 2);
        o.abilities.stand_at(WeaponStyle::DualWeapons);
        set(&r, o, HEALTH, BASE, 100.0);
        set(&r, o, HEALTH, MODIFIER, 20.0);
        set(&r, o, HEALTH, CURRENT, 119.0);
        set(&r, o, 8, BASE, 50.0);
        set(&r, o, 8, MODIFIER, 10.0);
        set(&r, o, 8, CURRENT, 60.0);
        let saved = saved_properties(&w, Some(&rows), w.get(c).unwrap());
        assert_eq!(get(&r, &saved, 8, MODIFIER), 0.0, "the conditional passive out");
        assert_eq!(get(&r, &saved, 8, CURRENT), 50.0, "clamped by its taking off");
        assert_eq!(get(&r, &saved, HEALTH, TOTAL), 120.0);
        assert_eq!(
            get(&r, &saved, HEALTH, CURRENT),
            120.0,
            "taken off to 100, put back on at full"
        );
        let live = w.get(c).unwrap();
        assert_eq!(
            (get(&r, live, HEALTH, CURRENT), get(&r, live, 8, CURRENT)),
            (119.0, 60.0)
        );
    }
}
