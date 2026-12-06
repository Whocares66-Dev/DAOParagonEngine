//! The creature's requirements: what it answers of itself to the interface, the camera and its rules (its effects held,
//! its appearance's columns, its interactive sparkle, its camera range, its map dot).

use super::*;
use crate::game::effects::EffectData;
use crate::game::effects::animation::EFFECT_PARALYZE;
use crate::world::creature::effect_queries::{
    appearance_has_turn_attacks, can_bleed, creature_should_show_interactive_effect, has_paralyze_effect,
    has_poison_effect, within_camera_range,
};
use crate::world::creature::minimap::get_minimap_flags;

/// EFFECT_TYPE_POISON's id (0x401), the type `HasPoisonEffect` asks (0x006B9119).
const POISON: i32 = 0x401;

/// An effect of `kind`, valid unless `invalid`, with no creator, ability, id or duration type to speak of.
fn effect(kind: i32, invalid: bool) -> EffectData {
    EffectData {
        kind,
        invalid,
        ..Default::default()
    }
}

/// When asked for a paralysis or a poison, the creature shall immediately answer whether it holds one valid effect or
/// more of that type (8, 0x401), of any creator, ability, id or duration type. [HasParalyzeEffect 0x006B9050:
/// 0x006B9081-0x006B9089, 0x006B90C1; HasPoisonEffect 0x006B90E0: 0x006B9111-0x006B9119, 0x006B9154; 0x00A64D10]
#[test]
fn a_paralysis_or_a_poison_is_a_valid_effect_of_its_type() {
    let any = |kind| EffectData {
        kind,
        creator: 41,
        ability: 300,
        id: 12,
        duration_type: 2,
        ..Default::default()
    };
    struct Row {
        case: &'static str,
        held: Vec<EffectData>,
        paralysed: bool,
        poisoned: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "none held", held: vec![], paralysed: false, poisoned: false },
        Row { case: "a paralysis", held: vec![effect(EFFECT_PARALYZE, false)], paralysed: true, poisoned: false },
        Row { case: "a poison", held: vec![effect(POISON, false)], paralysed: false, poisoned: true },
        Row { case: "of any creator, ability, id, duration", held: vec![any(EFFECT_PARALYZE), any(POISON)], paralysed: true, poisoned: true },
        Row { case: "two of each", held: vec![effect(EFFECT_PARALYZE, false), effect(EFFECT_PARALYZE, false), effect(POISON, false), effect(POISON, false)], paralysed: true, poisoned: true },
        Row { case: "other types", held: vec![effect(7, false), effect(0x400, false), effect(0x402, false), effect(1014, false)], paralysed: false, poisoned: false },
        Row { case: "invalid ones", held: vec![effect(EFFECT_PARALYZE, true), effect(POISON, true)], paralysed: false, poisoned: false },
        Row { case: "invalid ones beside valid", held: vec![effect(EFFECT_PARALYZE, true), effect(EFFECT_PARALYZE, false), effect(POISON, true), effect(POISON, false)], paralysed: true, poisoned: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for e in row.held {
            give_effect(&mut w, c, e);
        }
        assert_eq!(has_paralyze_effect(&w, c), row.paralysed, "{}", row.case);
        assert_eq!(has_poison_effect(&w, c), row.poisoned, "{}", row.case);
    }
}

/// When asked whether an appearance can bleed, the creature shall immediately answer apr_base's BCanBleed of that row
/// as not 0, and true where the row has no such cell. [CanBleed 0x006A3A30: 0x006A3A3C, 0x006A3A49, 0x006A3A55,
/// 0x006A3A6C-0x006A3A73]
#[test]
fn an_appearance_bleeds_by_its_bcanbleed() {
    const BLEEDING: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (crate::TABLE_APPEARANCE, "BCanBleed", 1, 0),
            (crate::TABLE_APPEARANCE, "BCanBleed", 2, 1),
            (crate::TABLE_APPEARANCE, "BCanBleed", 3, 5),
        ],
        ..crate::test_support::Tables::NONE
    };
    struct Row {
        case: &'static str,
        appearance: i32,
        bleeds: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a cell of 0", appearance: 1, bleeds: false },
        Row { case: "a cell of 1", appearance: 2, bleeds: true },
        Row { case: "a cell of 5", appearance: 3, bleeds: true },
        Row { case: "no cell", appearance: 9, bleeds: true },
    ];
    for row in rows {
        assert_eq!(can_bleed(&BLEEDING, row.appearance), row.bleeds, "{}", row.case);
    }
}

/// When an attack asks whether the attacker's appearance turns to attack, the creature shall immediately answer its own
/// appearance row's HasTurnAttacks as not 0, and false where the row has no such cell. [GetAppearanceHasTurnAttacks
/// 0x006A8AA0: 0x006A8AA6; AttackPrepare 0x007A6150: 0x007A62C4]
#[test]
fn an_appearance_turns_to_attack_by_its_has_turn_attacks() {
    const TURN_ROWS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (crate::TABLE_APPEARANCE, "HasTurnAttacks", 10, 1),
            (crate::TABLE_APPEARANCE, "HasTurnAttacks", 11, 2),
            (crate::TABLE_APPEARANCE, "HasTurnAttacks", 12, 0),
        ],
        ..crate::test_support::Tables::NONE
    };
    struct Row {
        case: &'static str,
        appearance: i32,
        turns: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a cell of 1", appearance: 10, turns: true },
        Row { case: "a cell of 2", appearance: 11, turns: true },
        Row { case: "a cell of 0", appearance: 12, turns: false },
        Row { case: "no cell", appearance: 99, turns: false },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        of_appearance(&mut w, c, row.appearance);
        let own = w.model_state(c).unwrap().appearance;
        assert_eq!(appearance_has_turn_attacks(&TURN_ROWS, own), row.turns, "{}", row.case);
    }
}

/// When the interface asks for a creature's interactive sparkle, the creature shall immediately answer true exactly
/// when it is dead, interactive and holds loot (money, a droppable item carried or worn). [ShouldShowInteractiveEffect
/// 0x006BA840: 0x006BA84A, 0x006BA85B, 0x006BA864; HasLootableItems 0x006A90D0]
#[test]
fn a_dead_interactive_creature_with_loot_shows_its_sparkle() {
    #[derive(Clone, Copy)]
    enum Loot {
        Nothing,
        Money,
        NotDroppable,
        Carried,
        Worn,
    }
    struct Row {
        case: &'static str,
        dead: bool,
        interactive: Option<i32>,
        loot: Loot,
        shows: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "dead, interactive by default, money", dead: true, interactive: None, loot: Loot::Money, shows: true },
        Row { case: "dead, interactive, money", dead: true, interactive: Some(1), loot: Loot::Money, shows: true },
        Row { case: "living", dead: false, interactive: None, loot: Loot::Money, shows: false },
        Row { case: "not interactive", dead: true, interactive: Some(0), loot: Loot::Money, shows: false },
        Row { case: "nothing to loot", dead: true, interactive: None, loot: Loot::Nothing, shows: false },
        Row { case: "an item not droppable", dead: true, interactive: None, loot: Loot::NotDroppable, shows: false },
        Row { case: "a droppable item carried", dead: true, interactive: None, loot: Loot::Carried, shows: true },
        Row { case: "a droppable item worn", dead: true, interactive: None, loot: Loot::Worn, shows: true },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        match row.loot {
            Loot::Nothing => {}
            Loot::Money => w.set_money(c, 5),
            Loot::NotDroppable => _ = carried(&mut w, c, false),
            Loot::Carried => _ = droppable(&mut w, c, false),
            Loot::Worn => _ = droppable(&mut w, c, true),
        }
        if let Some(v) = row.interactive {
            template_field(&mut w, c, "interaction.interactive", v);
        }
        if row.dead {
            set(&mut w, c, HEALTH, CURRENT, 0.0);
        }
        assert_eq!(
            creature_should_show_interactive_effect(&w, c),
            row.shows,
            "{}",
            row.case
        );
    }
    let (mut w, area) = world();
    let bag = placeable(&mut w, area, Vec3::ZERO);
    w.set_money(bag, 5);
    assert!(
        !creature_should_show_interactive_effect(&w, bag),
        "a placeable: the creature's rule alone"
    );
    assert!(
        !creature_should_show_interactive_effect(&w, OBJECT_INVALID),
        "no object"
    );
}

/// When the camera asks whether a creature is within its range, the creature shall immediately answer true exactly when
/// the camera's own test passes, a party exists and the party has seen it. [CCCreature::IsWithinCameraRange 0x006A3E80:
/// 0x006A3E8A, 0x006A3E99, 0x006A3E9B, 0x006A3EA3; CCObject::IsWithinCameraRange 0x00694DF0]
#[test]
fn a_creature_is_in_camera_range_once_the_party_has_seen_it() {
    struct Row {
        case: &'static str,
        object_in_range: bool,
        party: bool,
        seen: bool,
        within: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "in range, a party, seen", object_in_range: true, party: true, seen: true, within: true },
        Row { case: "out of the camera's range", object_in_range: false, party: true, seen: true, within: false },
        Row { case: "no party", object_in_range: true, party: false, seen: true, within: false },
        Row { case: "not seen by the party", object_in_range: true, party: true, seen: false, within: false },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        if row.seen {
            w.creature_data_mut(c).seen_by_party = true;
        }
        if !row.party {
            no_party(&mut w);
        }
        assert_eq!(
            within_camera_range(&w, c, row.object_in_range),
            row.within,
            "{}",
            row.case
        );
    }
}

/// When the map asks a creature's minimap flags, the creature shall immediately answer the sum of 1 (hostile), 2 (in
/// the party), 4 (shown as an ally) and 8 (controlled), 0 for none or no creature. [GetMinimapFlags 0x006A4270:
/// 0x006A427F, 0x006A4297-0x006A42A3, 0x006A42B5, 0x006A42C9, 0x006A42CE, 0x006A42D9; ShowAsAllyOnMap 0x006665C0]
#[test]
fn the_minimap_flags_add_their_bits() {
    use crate::scripting::commands::names::SHOW_AS_ALLY_ON_MAP;
    struct Row {
        case: &'static str,
        hostile: bool,
        member: bool,
        ally: Option<i32>,
        controlled: bool,
        flags: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "none", hostile: false, member: false, ally: None, controlled: false, flags: 0 },
        Row { case: "hostile", hostile: true, member: false, ally: None, controlled: false, flags: 1 },
        Row { case: "in the party", hostile: false, member: true, ally: None, controlled: false, flags: 2 },
        Row { case: "shown as an ally", hostile: false, member: false, ally: Some(1), controlled: false, flags: 4 },
        Row { case: "shown as an ally by any int not 0", hostile: false, member: false, ally: Some(9), controlled: false, flags: 4 },
        Row { case: "shown as an ally, then cleared", hostile: false, member: false, ally: Some(0), controlled: false, flags: 0 },
        Row { case: "the controlled creature", hostile: false, member: false, ally: None, controlled: true, flags: 8 },
        Row { case: "all four", hostile: true, member: true, ally: Some(1), controlled: true, flags: 15 },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let hero = w.hero();
        if row.hostile {
            template_field(&mut w, c, "creature.hostility.is_hostile", 1);
        }
        if row.member {
            joins_party(&mut w, c);
        }
        if let Some(v) = row.ally {
            call(&mut w, hero, SHOW_AS_ALLY_ON_MAP, &[O(c), I(1)]);
            call(&mut w, hero, SHOW_AS_ALLY_ON_MAP, &[O(c), I(v)]);
        }
        let controlled = if row.controlled { c } else { hero };
        assert_eq!(get_minimap_flags(&w, c, controlled), row.flags, "{}", row.case);
    }
    let (mut w, area) = world();
    let hero = w.hero();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(
        get_minimap_flags(&w, hero, OBJECT_INVALID),
        2,
        "no controlled creature: the hero gets no 8"
    );
    assert_eq!(get_minimap_flags(&w, c, OBJECT_INVALID), 0);
    let none = gone(&mut w, area);
    assert_eq!(get_minimap_flags(&w, none, none), 0, "no creature");
}
