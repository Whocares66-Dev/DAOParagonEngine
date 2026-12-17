//! The creature's requirements: the player's character, its CharType byte (+0x7D4) as IsHero reads it and a destroy
//! spares it; a creature as its constructor makes it (`CCCreature::InitMembers` 0x006B4070); and `CCCreature::
//! RestoreState` (0x006A8AC0), which a load runs.

use super::*;
use crate::scripting::commands::names::{GET_STEALTH_ENABLED, IS_HERO};
use crate::world::creature::char_type::NO_CHAR_TYPE;

/// When a script asks IsHero of an object, the creature shall immediately answer 1 for a creature whose CharType is
/// exactly 1 and 0 for anything else. [IsHero 0x00660A20: GetObjectById's JZ at 0x00660A54, the cast's JZ at
/// 0x00660A61, CMP byte +0x7D4, 1 at 0x00660A6C, MOV EDI, 1 at 0x00660A75]
#[test]
fn is_hero_answers_a_creatures_char_type_of_1() {
    /// The object a case asks of.
    #[derive(Clone, Copy)]
    enum Of {
        TheHero,
        Creature(Option<i32>),
        Placeable,
        Area,
        Destroyed,
        Invalid,
    }
    struct Case {
        name: &'static str,
        of: Of,
        answer: i32,
    }
    let case = |name, of, answer| Case { name, of, answer };
    let cases = [
        case("the world's hero, from its make", Of::TheHero, 1),
        case("a template's CharType 1", Of::Creature(Some(1)), 1),
        case("CharType 2", Of::Creature(Some(2)), 0),
        case("the constructor's CharType", Of::Creature(Some(NO_CHAR_TYPE)), 0),
        case("no CharType given", Of::Creature(None), 0),
        case("a placeable whose state says 1", Of::Placeable, 0),
        case("an area whose state says 1", Of::Area, 0),
        case("a creature destroyed", Of::Destroyed, 0),
        case("OBJECT_INVALID", Of::Invalid, 0),
    ];
    for c in cases {
        let (mut w, area) = world();
        let hero = w.hero();
        let o = match c.of {
            Of::TheHero => hero,
            Of::Creature(char_type) => {
                let it = creature(&mut w, area, 0, Vec3::ZERO);
                if let Some(v) = char_type {
                    template_field(&mut w, it, "creature.profile.char_type", v);
                }
                it
            }
            Of::Placeable => {
                let p = placeable(&mut w, area, Vec3::ZERO);
                template_field(&mut w, p, "creature.profile.char_type", 1);
                p
            }
            Of::Area => {
                template_field(&mut w, area, "creature.profile.char_type", 1);
                area
            }
            Of::Destroyed => {
                let gone = creature(&mut w, area, 0, Vec3::ZERO);
                w.destroy(gone);
                gone
            }
            Of::Invalid => OBJECT_INVALID,
        };
        assert_eq!(int(&mut w, hero, IS_HERO, &[O(o)]), c.answer, "{}", c.name);
    }
}

/// When a destroy event falls due for a creature whose CharType is 1, the creature shall never be destroyed; another
/// creature is. [CCCreature's event handler 0x006A25C0, which drops the destroy event (0xB) for CharType 1;
/// CCObject::EventHandler 0x00698A50]
#[test]
fn a_destroy_spares_a_char_type_1_creature() {
    struct Case {
        name: &'static str,
        char_type: i32,
        kept: bool,
    }
    let case = |name, char_type, kept| Case { name, char_type, kept };
    let cases = [case("CharType 1", 1, true), case("CharType 2", 2, false)];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        template_field(&mut w, it, "creature.profile.char_type", c.char_type);
        crate::world::destroy::queue(&mut w, it, 0);
        w.destroy_due();
        assert_eq!(w.get(it).is_some(), c.kept, "{}", c.name);
    }
}

/// When a creature is made, the creature shall immediately answer a script's reads with its constructor's values:
/// IsHero 0, GetCombatState 0, GetStealthEnabled 0, and IsPerceiving 0 for any creature. [CCCreature::InitMembers
/// 0x006B4070: CharType 0x006B453E, SetCombatState(0) 0x006B4597, stealth +0x7F0 0x006B4545, the perceived set +0xC18
/// 0x006B457F]
#[test]
fn a_creature_made_answers_its_constructors_values() {
    struct Case {
        name: &'static str,
        command: u16,
        asks_of_the_hero: bool,
        answer: i32,
    }
    let case = |name, command, asks_of_the_hero, answer| Case {
        name,
        command,
        asks_of_the_hero,
        answer,
    };
    let cases = [
        case("IsHero", IS_HERO, false, 0),
        case("GetCombatState", GET_COMBAT_STATE, false, 0),
        case("GetStealthEnabled", GET_STEALTH_ENABLED, false, 0),
        case("IsPerceiving the hero", IS_PERCEIVING, true, 0),
    ];
    for c in cases {
        let (mut w, area) = world();
        let hero = w.hero();
        let it = template_creature(&mut w, area, 0, Vec3::ZERO);
        let args = if c.asks_of_the_hero {
            vec![O(it), O(hero)]
        } else {
            vec![O(it)]
        };
        assert_eq!(int(&mut w, it, c.command, &args), c.answer, "{}", c.name);
    }
}

/// When RestoreState runs on the player's character, the creature shall immediately make every item of its backpack
/// droppable and leave its plot items as they were. [CCCreature::RestoreState 0x006A8AC0: MakeAllItemsDroppable
/// 0x007614B0 over the backpack (Inventory +0x8), never over the plot items (+0x18) at 0x006A8AF5]
#[test]
fn restore_state_makes_the_heros_backpack_droppable() {
    struct Case {
        name: &'static str,
        plot: bool,
        droppable: bool,
    }
    let case = |name, plot, droppable| Case { name, plot, droppable };
    let cases = [case("an item packed", false, true), case("a plot item", true, false)];
    for c in cases {
        let (mut w, _) = world();
        let hero = w.hero();
        let item = carried(&mut w, hero, c.plot);
        crate::world::creature::restore_state::restore_state(&mut w, &crate::test_support::Tables::NONE, hero);
        let droppable = w.item(item).unwrap().droppable;
        assert_eq!(droppable, c.droppable, "{}", c.name);
    }
}

/// When RestoreState runs on a creature, the creature shall immediately hold the AI level its chooser gives, 4 for the
/// controlled creature and 1 for one in its area, less 1 while dead. [CCCreature::RestoreState 0x006A8AC0:
/// UpdateAILevel (slot +0x154) 0x006A53E0 at 0x006A8B5D; 0x007C49B0]
#[test]
fn restore_state_chooses_the_ai_level() {
    struct Case {
        name: &'static str,
        the_hero: bool,
        level: i32,
    }
    let case = |name, the_hero, level| Case { name, the_hero, level };
    let cases = [
        case("the controlled hero", true, 4),
        case("a stranger in its area, its health never written: dead", false, 0),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = if c.the_hero {
            w.hero()
        } else {
            template_creature(&mut w, area, 0, Vec3::ZERO)
        };
        crate::world::creature::restore_state::restore_state(&mut w, &crate::test_support::Tables::NONE, it);
        assert_eq!(crate::ai::ai_level::ai_level(&w, it), c.level, "{}", c.name);
    }
}

/// RestoreState 0x006A8AC0 calls Play(GetNextAnimation(), 1, -2, 1) after UpdateAILevel.
/// Even without a loaded model, CCCreature::Play 0x006AA7E0 sets the owner's rate to zero.
#[test]
fn clip_sites_restore_state_stops_alignment() {
    let (mut w, area) = world();
    let hero = w.hero();
    let partner = template_creature(&mut w, area, 0, Vec3::ZERO);
    let record = w.sync_align_mut(hero).unwrap().record_mut();
    record.creature = Some(partner);
    record.a = Some(3);
    record.b = Some(0);
    record.rate = 1.0;
    assert!(w.sync_rate_runs(hero));
    crate::world::creature::restore_state::restore_state(&mut w, &crate::test_support::Tables::NONE, hero);
    assert!(!w.sync_rate_runs(hero));
}
