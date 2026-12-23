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
//!    ([`reapply_passives_for_weapons`]);
//! 4. a save writes the properties with every passive off for the style and on for no style, so the save holds the
//!    unconditional passives and none of the conditional ones ([`saved_properties`]); the live creature is left as it
//!    was.
//!
//! After a save's load the properties are the saved ones and the style no style ([`properties_loaded`]): the first
//! equip that gives a style puts the conditional passives back.

use crate::game::Game;
use crate::game::abilities::held::Abilities;
use crate::game::combat::{HEALTH, is_creature};
use crate::game::items;
use crate::tables::{abi_base, passive_abilities};
use crate::world::World;
use crate::world::creature::life;
use crate::world::game::Data;
use crate::world::properties::set::CreatureProperties;
use crate::world::properties::{CURRENT, MODIFIER, TOTAL};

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

/// What an ability's passive adds while its creature wields its weapons in `style`: each property and its amount times
/// the style's factor, in the row's order (0x0071B600). No `Passive_ID`, or a row with none, adds nothing. The factor
/// is 1 for an unconditional row, else 1 for a style whose bit the row has and 0 for any other (the jump table at
/// 0x0071B6CD). The pairs Prop1/Modifier1 to Prop3/Modifier3 are read in turn and the walk ends at the first Prop of 0
/// or the first Modifier the row lacks (0x0071B8FB). Every pair the walk reaches is answered, an amount of 0 too: the
/// exe adds each (`AddModifier` 0x0071B2D0 with flag 1), which puts a depletable's current back within its total
/// (0x0079C8B0) and tells health, whatever the amount.
struct Passive {
    conditional: i32,
    pairs: [(i32, Option<f32>); 3],
}

impl Passive {
    fn read(tables: &dyn Data, ability: i32) -> Option<Self> {
        let row = abi_base::passive_id(tables, ability);
        (row != 0).then(|| Self {
            conditional: passive_abilities::conditional(tables, row),
            pairs: passive_abilities::pairs(tables, row),
        })
    }

    fn amounts(&self, style: WeaponStyle) -> impl Iterator<Item = (i32, f32)> + use<> {
        let factor = if self.conditional == 0 || style.bit().is_some_and(|bit| self.conditional & bit != 0) {
            1.0
        } else {
            0.0
        };
        self.pairs
            .into_iter()
            // 0x0071B8FB: a Prop of 0, or a Modifier the row lacks, ends the walk.
            .map_while(move |(property, amount)| Some((property, amount.filter(|_| property != 0)? * factor)))
    }
}

/// Active `(property, amount)` modifiers contributed by `ability`'s passive under `style`.
pub(crate) fn active_passive_amounts(tables: &dyn Data, ability: i32, style: WeaponStyle) -> Vec<(i32, f32)> {
    Passive::read(tables, ability).map_or_default(|p| p.amounts(style).filter(|&(_, v)| v != 0.0).collect())
}

/// Whether a health passive put on raises the current with it: the property is health, the maximum (health's total,
/// truncated: `CCCreature::GetMaxHealth` 0x006AB530) moved with the pair, and the current after the add, truncated, is
/// the maximum from before it (0x0071B873..0x0071B897). So a creature at full health stays full.
fn tops_up(max_before: i32, max_after: i32, current_after: i32) -> bool {
    max_before != max_after && current_after == max_before
}

/// An ability's passive put on or taken off for `style` (`CCCreatureStats::ApplyPassive` 0x0071B600): each pair in
/// turn added to (or taken from) its property's modifier with the stats' notifying add (`AddModifier` 0x0071B2D0,
/// flag 1: a health taken to 0 kills), and, putting on, health's current raised by the pair's amount where
/// [`tops_up`] holds. Each pair is finished, top-up and all, before the next.
pub(crate) fn apply_passive(
    game: &mut Game<'_>,
    creature: u32,
    ability: i32,
    style: WeaponStyle,
    direction: Direction,
) {
    if let Some(passive) = Passive::read(game.tables, ability) {
        apply(game, creature, &passive, style, direction);
    }
}

fn apply(game: &mut Game<'_>, creature: u32, passive: &Passive, style: WeaponStyle, direction: Direction) {
    let sign = match direction {
        Direction::On => 1.0,
        Direction::Off => -1.0,
    };
    let max_health =
        |game: &mut Game<'_>| life::property(game.world, game.tables, creature, HEALTH, TOTAL).map_or(-1, |t| t as i32);
    for (property, amount) in passive.amounts(style) {
        // A party-wide property (an id of 2000 and up) takes its pair like any other: the stats' add hands it to the
        // one shared set (`CreatureProperties::AddModifier` 0x0071A800) and tells no one.
        let max_before = (direction == Direction::On && property == HEALTH).then(|| max_health(game));
        life::update_property_flagged(game, creature, property, MODIFIER, amount * sign, true);
        if let Some(max_before) = max_before {
            let current_after =
                life::property(game.world, game.tables, creature, property, CURRENT).map_or(0, |c| c as i32);
            if tops_up(max_before, max_health(game), current_after) {
                life::update_property(game, creature, property, CURRENT, amount);
            }
        }
    }
}

/// The style of a creature's hands now (`GetWeaponStyleCondition` 0x0071A0C0); no style for anything but a creature.
pub(crate) fn weapon_style_of_hands(world: &World, tables: &dyn Data, creature: u32) -> WeaponStyle {
    if !is_creature(world, creature) {
        return WeaponStyle::NoStyle;
    }
    let (main, off, two_handed) = items::hand_types(world, tables, creature);
    WeaponStyle::of_hands(main, off, two_handed)
}

/// An item equipped or unequipped (`ReapplyPassivesForCondition` 0x0071B970, from `OnItemEquipped` 0x006C16E0 and
/// `OnItemUnequipped` 0x006C19F0): where the hands' style changed, each held ability, talents, spells, skills, item
/// abilities in turn, has its passive taken off for the old style and put on for the new before the next; then the
/// new style is kept. No other moment looks at the style.
pub(crate) fn reapply_passives_for_weapons(game: &mut Game<'_>, creature: u32) {
    let Some(o) = game.world.abilities(creature) else {
        return;
    };
    let style = weapon_style_of_hands(game.world, game.tables, creature);
    let held = o.weapon_style();
    if held == style || !is_creature(game.world, creature) {
        return;
    }
    let abilities = o.snapshot();
    for &ability in abilities.iter().flat_map(|lists| lists.iter().flatten()) {
        if let Some(passive) = Passive::read(game.tables, ability) {
            apply(game, creature, &passive, held, Direction::Off);
            apply(game, creature, &passive, style, Direction::On);
        }
    }
    if let Some(o) = game.world.abilities_mut(creature) {
        o.style = style;
    }
}

/// The creature as `CCCreatureStats::SaveToStruct` (0x0071BA40) writes its properties: every held ability's passive
/// taken off for the style it stands at and put on for no style (0x0071BB0D, 0x0071BB3D), so the modifiers written hold
/// the unconditional passives and none of the conditional ones, and the currents are as those changes leave them (a
/// health one passive short of full written full, by the top-up). The engine puts everything back after the write; here
/// the live creature's `properties` are not touched and a copy is answered.
pub fn saved_properties(
    tables: &dyn Data,
    abilities: &Abilities,
    properties: &CreatureProperties,
) -> CreatureProperties {
    let mut saved = properties.clone();
    let style = abilities.weapon_style();
    for &ability in abilities.iter() {
        let Some(passive) = Passive::read(tables, ability) else {
            continue;
        };
        for (property, amount) in passive.amounts(style) {
            saved.add(property, MODIFIER, -amount);
        }
        for (property, amount) in passive.amounts(WeaponStyle::NoStyle) {
            let max_before = (property == HEALTH).then(|| saved.value(HEALTH, TOTAL) as i32);
            saved.add(property, MODIFIER, amount);
            if let Some(max_before) = max_before
                && tops_up(
                    max_before,
                    saved.value(HEALTH, TOTAL) as i32,
                    saved.value(property, CURRENT) as i32,
                )
            {
                saved.add(property, CURRENT, amount);
            }
        }
    }
    saved
}

/// A creature whose properties a save has just restored: its stats read as new ones are, the style no style. The saved
/// modifiers hold the unconditional passives only ([`saved_properties`]); the restored equipment's on-equip, which
/// works the style out again ([`reapply_passives_for_weapons`]), puts the conditional ones on. The exe's creature is
/// made for the load and its stats are the constructor's (0x0071EA8F); Paragon's was made from its template first, and
/// its template's equipment may have set a style.
pub fn properties_loaded(world: &mut World, creature: u32) {
    if let Some(o) = world.abilities_mut(creature) {
        o.style = WeaponStyle::NoStyle;
    }
}

#[cfg(test)]
mod tests {
    use super::{Direction, WeaponStyle, apply_passive};
    use crate::game::Game;
    use crate::math::Vec3;
    use crate::tables::{abi_base, passive_abilities};
    use crate::test_support::TableRows;
    use crate::world::World;
    use crate::world::creature::life;
    use crate::world::properties::MODIFIER;
    use crate::world::properties::definitions::{Row, Rows};
    use crate::world::properties::property::Kind;
    use crate::world::properties::set::PARTY_FIRST;
    use crate::world::state::object::ObjectType;

    /// `ApplyPassive` (0x0071B600) adds every pair through the stats' `AddModifier` (0x0071B2D0), whose set hands an id
    /// of 2000 and up to the one party-wide set (`CreatureProperties::AddModifier` 0x0071A800): a passive naming a
    /// party-wide attribute moves the modifier every creature reads, with the creature's own pair beside it, and
    /// coming off takes both back. A party-wide simple property has no modifier to move (the row's class ignores the
    /// add), and does not end the walk.
    #[test]
    fn a_passive_0x0071b600_adds_a_party_wide_pair_to_the_shared_set() {
        const ABILITY: i32 = 50;
        const PASSIVE: i32 = 3;
        const OWN: i32 = 1;
        const PARTY_SIMPLE: i32 = PARTY_FIRST + 1;
        let row = |kind| Row {
            kind,
            min: 0.0,
            max: 999.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        let mut rows = Rows::new();
        rows.insert(OWN, row(Kind::Attribute));
        rows.insert(PARTY_FIRST, row(Kind::Attribute));
        rows.insert(PARTY_SIMPLE, row(Kind::Simple));
        let mut w = World::default();
        w.set_property_rows(rows);
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let [holder, other] = ["c", "d"].map(|tag| w.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO));
        let tables = TableRows::default()
            .int(abi_base::ID, "Passive_ID", ABILITY, PASSIVE)
            .int(passive_abilities::ID, "Prop1", PASSIVE, PARTY_SIMPLE)
            .float(passive_abilities::ID, "Modifier1", PASSIVE, 9.0)
            .int(passive_abilities::ID, "Prop2", PASSIVE, PARTY_FIRST)
            .float(passive_abilities::ID, "Modifier2", PASSIVE, 4.0)
            .int(passive_abilities::ID, "Prop3", PASSIVE, OWN)
            .float(passive_abilities::ID, "Modifier3", PASSIVE, 2.0);
        // The modifiers of (the simple party row, the party attribute, the creature's own attribute), as `o` reads.
        let modifiers = |w: &mut World, o: u32| {
            [PARTY_SIMPLE, PARTY_FIRST, OWN].map(|p| life::property(w, &tables, o, p, MODIFIER).expect("a creature"))
        };
        for (direction, shared, own) in [(Direction::On, 4.0, 2.0), (Direction::Off, 0.0, 0.0)] {
            let mut game = Game::bare(&mut w);
            game.tables = &tables;
            apply_passive(&mut game, holder, ABILITY, WeaponStyle::NoStyle, direction);
            let read = [holder, other].map(|o| modifiers(&mut w, o));
            assert_eq!(read, [[0.0, shared, own], [0.0, shared, 0.0]], "{direction:?}");
        }
    }
}
