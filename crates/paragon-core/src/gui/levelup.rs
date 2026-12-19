//! Spending a level's points as the level-up screen's confirm does (DAOLib dev/CHARGEN.md, "Level-up", read in the exe
//! and the scripts by lib-agent-2). The screen is the movie's: it checks the points and the state of an ability itself,
//! then sends the engine one message per change, and the engine raises a script event for each and hands it at once to
//! the module, where `sys_chargen` applies it without a check of its own:
//!
//! - `EVENT_TYPE_CHARGEN_START` (44), int 0 = 1 (`CHARGEN_MODE_LEVELUP`), as the screen opens;
//! - `EVENT_TYPE_CHARGEN_ASSIGN_ATTRIBUTES` (50), int 0 the attribute (properties 1 to 6), int 1 the points: the base
//!   of property 34 (`PROPERTY_SIMPLE_ATTRIBUTE_POINTS`) falls by them and the attribute's base rises;
//! - `EVENT_TYPE_CHARGEN_ASSIGN_ABILITIES` (51), int 0 the ability (negative: taken back), int 1 0 for a skill, talent
//!   or spell (a skill takes property 35, any other 36, one point where the creature lacks it) and 1 for a
//!   specialization (property 38); the ability is then added (`AddAbility`, and the first free quickslot);
//! - `EVENT_TYPE_CHARGEN_END` (59), int 0 = 1, int 1 = 1: the tactics slots, `SetCanLevelUp` from the points left,
//!   and the regeneration of a higher level. It commits nothing more.
//!
//! What the movie checks, and the host must in its place, is made here: [`plan`] works out the events of a spending and
//! refuses it, with the reason, before anything is applied (the scripts would take a point that is not there, and add
//! an ability whose prerequisite is missing). An ability needs the state the screen shows as "can learn" (chains.rs: 2,
//! from `IsAbilityAvailable`: the level, the prerequisite ability, the prerequisite attribute; and the creature's class
//! gate and the level-up mode's `ShowInCharGen`) and a point of its kind. A specialization is not in the screen's
//! chains (it has its own list), so it is asked for `IsAbilityAvailable` and a specialization point alone.

use crate::game::Game;
use crate::tables::abi_base;

/// The simple properties that hold the points to spend (core's `PROPERTY_SIMPLE_*`; 38 is the specialization points,
/// which `sys_chargen` uses as a bare number).
pub const ATTRIBUTE_POINTS: i32 = 34;
pub const SKILL_POINTS: i32 = 35;
pub const TALENT_POINTS: i32 = 36;
const SPECIALIZATION_POINTS: i32 = 38;

/// The attributes, properties 1 to 6 (strength, dexterity, willpower, magic, cunning, constitution).
pub const ATTRIBUTES: std::ops::RangeInclusive<i32> = 1..=6;

/// The events the screen raises on the module (`EVENT_TYPE_CHARGEN_*`; the start, 44, is the host's).
pub const CHARGEN_ASSIGN_ATTRIBUTES: i32 = 50;
pub const CHARGEN_ASSIGN_ABILITIES: i32 = 51;
pub const CHARGEN_END: i32 = 59;
/// `EVENT_TYPE_CHARGEN_AUTOLEVEL`: `[event+0x20] = 0x38` in `GUICharGenBase::HandleMessage_AutoLevelUpMessage`
/// (0x007FCFDE).
pub const CHARGEN_AUTOLEVEL: i32 = 56;

/// abi_base's number among the m2da tables, and the ability type of a skill.
const SKILL: i32 = 3;
/// The level-up mode of `ShowInCharGen` and of `FindAbilityChains`.
const LEVELUP_MODE: i32 = 2;

/// What to spend: attribute points by attribute (properties 1 to 6), the specializations, and the skills, talents and
/// spells to learn, in the order they are learnt (a later one may need an earlier, or a specialization: the screen's
/// player picks the specialization before its talents).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Spending {
    pub attributes: Vec<(i32, i32)>,
    pub abilities: Vec<i32>,
    pub specializations: Vec<i32>,
}

/// The points a creature has to spend: attribute, skill, talent (and spell) and specialization points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Points {
    pub attribute: f32,
    pub skill: f32,
    pub talent: f32,
    pub specialization: f32,
}

/// The points a creature has to spend (the totals of properties 34, 35, 36 and 38).
pub fn points(game: &mut Game<'_>, creature: u32) -> Points {
    let mut get = |p| {
        crate::world::creature::life::property(game.world, game.tables, creature, p, crate::world::properties::TOTAL)
            .unwrap_or(0.0)
    };
    Points {
        attribute: get(ATTRIBUTE_POINTS),
        skill: get(SKILL_POINTS),
        talent: get(TALENT_POINTS),
        specialization: get(SPECIALIZATION_POINTS),
    }
}

/// An event to raise on the module with the creature as object 0: its number and ints.
pub type Step = (i32, Vec<i32>);

/// The events of a spending, in the order the screen raises them, or the reason it is refused: nothing is applied here
/// and the creature is as it was when this returns (the checks work on a copy of its abilities and properties that is
/// put back). The events are those between `CHARGEN_START` and `CHARGEN_END`, which the caller raises around them.
pub fn plan(game: &mut Game<'_>, creature: u32, spend: &Spending) -> Result<Vec<Step>, String> {
    if game
        .world
        .get(creature)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
    {
        return Err(format!("object {creature} is not a creature"));
    }
    let saved = (
        game.world.abilities(creature).cloned(),
        game.world.properties(creature).cloned(),
    );
    let result = plan_checked(game, creature, spend);
    if let (Some(abilities), Some(o)) = (saved.0, game.world.abilities_mut(creature)) {
        *o = abilities;
    }
    if let (Some(properties), Some(o)) = (saved.1, game.world.properties_mut(creature)) {
        *o = properties;
    }
    result
}

fn plan_checked(f: &mut Game<'_>, creature: u32, spend: &Spending) -> Result<Vec<Step>, String> {
    use crate::world::properties::BASE;
    let mut left = points(f, creature);
    crate::world::properties::read_property_tables(f.world, f.tables);
    let mut steps: Vec<Step> = Vec::new();
    // The attributes first: a prerequisite attribute of an ability may be one of these.
    let mut seen = Vec::new();
    for &(attribute, n) in &spend.attributes {
        if !ATTRIBUTES.contains(&attribute) {
            return Err(format!(
                "{attribute} is not an attribute (1 strength to 6 constitution)"
            ));
        }
        if seen.contains(&attribute) {
            return Err(format!("attribute {attribute} is given twice"));
        }
        seen.push(attribute);
        if n < 0 {
            return Err(format!(
                "attribute {attribute}: {n} points is a refund, which only the screen's own session may take back"
            ));
        }
        if n == 0 {
            continue;
        }
        if left.attribute < n as f32 {
            return Err(format!(
                "attribute {attribute}: {n} points wanted, {} attribute points left",
                left.attribute
            ));
        }
        // The attribute's maximum: its row's Max (an attribute with no row is not held back).
        let max = f
            .world
            .properties(creature)
            .and_then(|o| o.property(attribute))
            .map_or(f32::MAX, crate::world::properties::property::Property::maximum);
        let base = crate::world::creature::life::property(f.world, f.tables, creature, attribute, BASE).unwrap_or(0.0);
        if base + n as f32 > max {
            return Err(format!(
                "attribute {attribute}: {base} and {n} more is above its maximum {max}"
            ));
        }
        left.attribute -= n as f32;
        if let Some(o) = f.world.properties_mut(creature) {
            o.set(attribute, BASE, base + n as f32);
        }
        steps.push((CHARGEN_ASSIGN_ATTRIBUTES, vec![attribute, n]));
    }
    let mut chosen: Vec<i32> = Vec::new();
    // The specializations before the abilities: a specialization's talents need it.
    for &ability in &spend.specializations {
        if ability <= 0 {
            return Err(format!("{ability} is not a specialization (a positive abi_base id)"));
        }
        if chosen.contains(&ability) {
            return Err(format!("ability {ability} is given twice"));
        }
        chosen.push(ability);
        if abi_base::ability_type(f.tables, ability).is_none() {
            return Err(format!("specialization {ability} has no row in abi_base"));
        }
        if f.world.abilities(creature).is_some_and(|o| o.holds(ability)) {
            return Err(format!("the creature already has ability {ability}"));
        }
        if left.specialization < 1.0 {
            return Err(format!("specialization {ability}: no specialization point left"));
        }
        if !crate::game::combat::ability_available(f.world, f.tables, creature, ability) {
            return Err(format!(
                "specialization {ability} cannot be learnt yet: {}",
                why_not(f, creature, ability)
            ));
        }
        left.specialization -= 1.0;
        learn(f, creature, ability);
        steps.push((CHARGEN_ASSIGN_ABILITIES, vec![ability, 1]));
    }
    for &ability in &spend.abilities {
        if ability <= 0 {
            return Err(format!("{ability} is not an ability to learn (a positive abi_base id)"));
        }
        if chosen.contains(&ability) {
            return Err(format!("ability {ability} is given twice"));
        }
        chosen.push(ability);
        let kind = abi_base::ability_type(f.tables, ability)
            .ok_or_else(|| format!("ability {ability} has no row in abi_base"))?;
        if !(1..=3).contains(&kind) {
            return Err(format!(
                "ability {ability} is not a skill, talent or spell (type {kind})"
            ));
        }
        if f.world.abilities(creature).is_some_and(|o| o.holds(ability)) {
            return Err(format!("the creature already has ability {ability}"));
        }
        let (points_left, name) = if kind == SKILL {
            (left.skill, "skill")
        } else {
            (left.talent, "talent and spell")
        };
        if points_left < 1.0 {
            return Err(format!("ability {ability}: no {name} point left"));
        }
        let listed = crate::gui::chains::ability_chains(f, creature, kind, LEVELUP_MODE);
        match listed.iter().find(|e| e.id == ability) {
            None => {
                return Err(format!(
                    "ability {ability} is not offered to this creature at level-up (its class gate, ShowInCharGen or orphanage)"
                ));
            }
            Some(e) if e.state != 2 => {
                return Err(format!(
                    "ability {ability} cannot be learnt yet: {}",
                    why_not(f, creature, ability)
                ));
            }
            Some(_) => {}
        }
        if kind == SKILL {
            left.skill -= 1.0;
        } else {
            left.talent -= 1.0;
        }
        learn(f, creature, ability);
        steps.push((CHARGEN_ASSIGN_ABILITIES, vec![ability, 0]));
    }
    Ok(steps)
}

/// A level-up's pick: it reaches the command native 0x00669AB0, which calls AddAbility (0x0071EAC0, at 0x00669BCB).
fn learn(f: &mut Game<'_>, creature: u32, ability: i32) {
    crate::game::abilities::giving::add_ability(
        f,
        creature,
        ability,
        None,
        crate::game::abilities::giving::Acquisition::Live,
    );
}

/// Which prerequisite of an ability a creature lacks (`IsAbilityAvailable`'s tests, combat.rs), in words.
fn why_not(game: &mut Game<'_>, creature: u32, ability: i32) -> String {
    let d = game.tables;
    let (level_needed, needs, attribute, value) = (
        abi_base::prereq_level(d, ability),
        abi_base::prereq_ability(d, ability),
        abi_base::prereq_attribute(d, ability),
        abi_base::prereq_att_value(d, ability),
    );
    let level =
        crate::world::creature::life::property(game.world, game.tables, creature, 15, crate::world::properties::TOTAL)
            .unwrap_or(0.0) as i32;
    if level < level_needed {
        return format!("it needs level {level_needed} and the creature is level {level}");
    }
    if needs != 0 && !game.world.abilities(creature).is_some_and(|c| c.holds(needs)) {
        return format!("it needs ability {needs} first");
    }
    if attribute != 0 {
        let have = crate::world::creature::life::property(
            game.world,
            game.tables,
            creature,
            attribute,
            crate::world::properties::BASE,
        )
        .unwrap_or(0.0);
        if have < value as f32 {
            return format!("it needs attribute {attribute} at {value} and the creature has {have}");
        }
    }
    "a prerequisite is not met".into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A talent line: 500 (level 2), 501 needing 500 and strength 14, a skill 600, a spell 700 of level 5, a hidden
    /// class row 12 that gates 800 (not had); a specialization 900 (level 2) and its talent 902.
    fn rows() -> crate::test_support::TableRows {
        // guitypes' row for GUIType 1, so each row has a record (`GuiAbilityRecords::Find` 0x0062C730) and
        // `AbilityChains::Build` (0x0062E050) lists it.
        let mut table = crate::test_support::TableRows::default().int(111, "CombatTraining", 1, 0);
        let ids = [500, 501, 600, 700, 800, 900, 902, 999];
        for row in ids {
            let kind = match row {
                500 | 501 | 800 | 900 | 902 | 999 => 1,
                600 => 3,
                700 => 2,
                _ => unreachable!("a row of the line"),
            };
            table = table
                .int(abi_base::ID, "AbilityType", row, kind)
                .int(abi_base::ID, "UseType", row, 1)
                .int(abi_base::ID, "GUIType", row, 1)
                .int(
                    abi_base::ID,
                    "PrereqAbility",
                    row,
                    match row {
                        501 => 500,
                        902 => 900,
                        _ => 0,
                    },
                )
                .int(
                    abi_base::ID,
                    "PrereqLevel",
                    row,
                    match row {
                        500 | 900 => 2,
                        700 => 5,
                        _ => 1,
                    },
                )
                .int(abi_base::ID, "PrereqAttribute", row, i32::from(row == 501))
                .int(abi_base::ID, "PrereqAttValue", row, if row == 501 { 14 } else { 0 })
                .int(abi_base::ID, "ShowInCharGen", row, if row == 999 { 1 } else { 7 });
        }
        table.ids(abi_base::ID, &ids)
    }

    /// A level 3 creature with strength 12 and 3 attribute, 2 skill, 2 talent and 1 specialization points.
    fn scene() -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
        let o = world.properties_mut(c).unwrap();
        for (p, v) in [(15, 3.0), (1, 12.0), (34, 3.0), (35, 2.0), (36, 2.0), (38, 1.0)] {
            o.store(p, crate::world::properties::BASE, v);
        }
        (world, c)
    }

    fn run(spend: &Spending) -> (Result<Vec<Step>, String>, World, u32) {
        let (mut world, c) = scene();
        let data = rows();
        let result = {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = &data;
            plan(&mut f.game, c, spend)
        };
        (result, world, c)
    }

    #[test]
    fn a_spending_is_the_screens_events_in_order() {
        let spend = Spending {
            attributes: vec![(1, 2), (4, 1)],
            abilities: vec![500, 501, 600],
            specializations: vec![900],
        };
        let (result, world, c) = run(&spend);
        // 501 needs 500 (learnt first in the same spending) and strength 14 (12 and the 2 points).
        assert_eq!(
            result.unwrap(),
            [
                (50, vec![1, 2]),
                (50, vec![4, 1]),
                (51, vec![900, 1]),
                (51, vec![500, 0]),
                (51, vec![501, 0]),
                (51, vec![600, 0]),
            ]
        );
        // Nothing was applied: the checks' copy was put back.
        assert!(world.abilities(c).unwrap().iter().next().is_none());
        let o = world.properties(c).unwrap();
        assert_eq!(o.value(1, crate::world::properties::BASE), 12.0);
        assert_eq!(o.value(34, crate::world::properties::BASE), 3.0);
    }

    /// A specialization's talent is taken in the same spending as the specialization, whatever order the call lists
    /// them in: the specialization is learnt first, as the screen's player picks it first.
    #[test]
    fn a_specializations_talent_is_taken_with_it() {
        let spend = Spending {
            abilities: vec![902],
            specializations: vec![900],
            ..Default::default()
        };
        let (result, _, _) = run(&spend);
        assert_eq!(result.unwrap(), [(51, vec![900, 1]), (51, vec![902, 0])]);
    }

    /// A point that is not there, or an ability whose prerequisite is missing, is refused with the reason.
    #[test]
    fn a_spending_the_creature_cannot_make_is_refused_with_the_reason() {
        let attributes = |attributes| Spending {
            attributes,
            ..Default::default()
        };
        let abilities = |abilities| Spending {
            abilities,
            ..Default::default()
        };
        let specializations = |specializations| Spending {
            specializations,
            ..Default::default()
        };
        let cases = [
            (attributes(vec![(1, 4)]), &["3 attribute points left"][..]),
            (attributes(vec![(7, 1)]), &["not an attribute"][..]),
            // Two talents' points, three asked: the skill's point is another kind and does not pay for a talent.
            (abilities(vec![500, 800, 501]), &["no talent and spell point left"][..]),
            (specializations(vec![900, 999]), &["no specialization point left"][..]),
            // Level 5 for the spell; the creature is level 3.
            (abilities(vec![700]), &["needs level 5", "level 3"][..]),
            // 501 without 500, and without the strength.
            (abilities(vec![501]), &["needs ability 500"][..]),
            (abilities(vec![500, 501]), &["attribute 1 at 14", "12"][..]),
            // Not shown at level-up (ShowInCharGen 1 is chargen alone), no row, had twice.
            (abilities(vec![999]), &["not offered"][..]),
            (abilities(vec![12345]), &["no row"][..]),
            (abilities(vec![500, 500]), &["twice"][..]),
            (specializations(vec![901]), &["no row"][..]),
        ];
        for (spend, reasons) in cases {
            let why = run(&spend).0.unwrap_err();
            for reason in reasons {
                assert!(why.contains(reason), "{spend:?}: {why}");
            }
        }
    }

    /// `IsAbilityAvailable` (0x0071BEF0) checks base attribute (ignoring modifiers) and integer-truncated level.
    /// `why_not` must report the exact same unmet prerequisite rather than falling through to a generic message.
    #[test]
    fn why_not_matches_is_ability_available_base_attribute_and_int_level() {
        let (mut world, c) = scene();
        let data = rows();
        // Equipment/buff modifier raises total strength to 16, while base strength remains 12 (< 14).
        world
            .properties_mut(c)
            .unwrap()
            .store(1, crate::world::properties::MODIFIER, 4.0);
        let spend = Spending {
            abilities: vec![500, 501],
            ..Default::default()
        };
        let why = {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = &data;
            plan(&mut f.game, c, &spend).unwrap_err()
        };
        assert!(why.contains("attribute 1 at 14") && why.contains("12"), "{why}");

        // Fractional level 4.9 truncates to 4 (< 5 required for spell 700).
        world
            .properties_mut(c)
            .unwrap()
            .store(15, crate::world::properties::BASE, 4.9);
        let spend = Spending {
            abilities: vec![700],
            ..Default::default()
        };
        let why = {
            let mut f = crate::scripting::delivery::functions(&mut world);
            f.game.tables = &data;
            plan(&mut f.game, c, &spend).unwrap_err()
        };
        assert!(why.contains("needs level 5") && why.contains("level 4"), "{why}");
    }
}
