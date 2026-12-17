//! The gate's requirements: whether a creature may use an ability now (`CCCreatureStats::CanUseAbility` 0x0071CE90),
//! its tests in their order, the cost and its class line (`SetClassHasMana` 0x0071A070), the cooldown's tag, the item
//! source (`HasAbilitySource` 0x0071C0A0, `CreatureAbilities::CanUseItem` 0x0062AA80) and the line the use conditions
//! leave written.

use super::*;
use crate::game::abilities::gate::{
    REASON_APPEARANCE_GROUP, REASON_CASTING, REASON_DISABLED, REASON_MELEE, REASON_NO_ITEM, REASON_NO_MANA,
    REASON_NO_STAMINA, REASON_RANGED, REASON_SHIELD, Refusal, can_use_ability, uses_mana,
};
use crate::game::combat::ability::{DISABLED, disabled_mask};
use crate::game::effects::{FLAG_DISABLE_COMBAT, FLAG_DISABLE_INPUT};
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND};
use crate::game::party::item_abilities::has_ability_source;

// The part's own fixtures, imported by start.rs and conjure.rs.

/// An ability abi_base has no row for: type 0.
const ROWLESS: i32 = 999;

/// bitm_base rows of [`USE_ROWS`]: a sword, a shield, a staff, a bow, a two-handed sword.
const SWORD: i32 = 2;
const A_SHIELD: i32 = 3;
const STAFF: i32 = 5;
const BOW: i32 = 6;
const GREATSWORD: i32 = 7;

/// The classes of cla_data: a warrior (BUsesMana 0) and a mage (1).
const WARRIOR: i32 = 1;
const MAGE: i32 = 2;

/// A cooldown running under (ability, tag) for `c`, 5 s left.
pub(super) fn cool(w: &mut World, c: u32, ability: i32, tag: &str) {
    running(w, c, ability, tag, 5.0, 4.0);
}

/// `CanUseAbility` of `ability` under `tag` for `caster`, with `rows`: the line left written, or the refusal.
fn gate_with(w: &mut World, rows: &TableRows, caster: u32, ability: i32, tag: &str) -> Result<Option<i32>, Refusal> {
    rule_with(w, rows, |f| can_use_ability(&mut f.game, caster, ability, tag))
}

/// [`gate_with`] with [`USE_ROWS`], the refusal cut to its line.
fn gate(w: &mut World, caster: u32, ability: i32, tag: &str) -> Result<Option<i32>, Option<i32>> {
    gate_with(w, &use_rows(), caster, ability, tag).map_err(|r| r.reason)
}

/// A living creature in a world of its own.
fn alone() -> (World, u32) {
    let (mut w, area) = world();
    let c = living(&mut w, area);
    (w, c)
}

/// When a creature's valid effects' flags hold 4 << the ability's type or 0x80, the gate shall immediately refuse it
/// with 223888 and status -8; another type's bit, or an invalid effect, does not. [CanUseAbility 0x0071CE90:
/// 0x0071CFA7..0x0071CFC3, 0x0071CFCD, the type 0 of a missing row 0x0071CEDB; EffectsHolder::GetEffectsFlags
/// 0x00A64740]
#[test]
fn an_effect_disabling_the_type_or_all_input_refuses_the_ability() {
    struct Row {
        case: &'static str,
        flags: i32,
        invalid: bool,
        ability: i32,
        refused: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "all input: a talent", flags: FLAG_DISABLE_INPUT, invalid: false, ability: PLAIN, refused: true },
        Row { case: "all input: a spell", flags: FLAG_DISABLE_INPUT, invalid: false, ability: USE_SPELL, refused: true },
        Row { case: "a talent's bit: a talent", flags: disabled_mask(1), invalid: false, ability: PLAIN, refused: true },
        Row { case: "a spell's bit: a talent passes", flags: disabled_mask(2), invalid: false, ability: PLAIN, refused: false },
        Row { case: "a spell's bit: a spell", flags: disabled_mask(2), invalid: false, ability: USE_SPELL, refused: true },
        Row { case: "no row is type 0: the combat bit", flags: FLAG_DISABLE_COMBAT, invalid: false, ability: ROWLESS, refused: true },
        Row { case: "no row is type 0: a spell's bit passes", flags: disabled_mask(2), invalid: false, ability: ROWLESS, refused: false },
        Row { case: "all input on an invalid effect: passes", flags: FLAG_DISABLE_INPUT, invalid: true, ability: PLAIN, refused: false },
    ];
    for row in rows {
        let (mut w, c) = alone();
        flagged(&mut w, c, row.flags, row.invalid);
        match gate_with(&mut w, &use_rows(), c, row.ability, "") {
            Err(refusal) if row.refused => {
                assert_eq!(
                    (refusal.reason, refusal.status),
                    (Some(REASON_DISABLED), DISABLED),
                    "{}",
                    row.case
                );
            }
            other => assert_eq!(other.map_err(|r| r.reason), Ok(None), "{}", row.case),
        }
    }
}

/// When the gate refuses a cost, it shall immediately write 376267 for a class whose cla_data BUsesMana is not 0 and
/// 376268 for one whose is 0 or missing. [CanUseAbility 0x0071CE90: 0x0071D0DF..0x0071D0ED; SetClassHasMana 0x0071A070:
/// SETNZ at 0x0071A0B2, the 0 at 0x0071A09D; SetClass 0x0071B070 calling it at 0x0071B0D3]
#[test]
fn a_refused_cost_writes_the_mana_or_the_stamina_line_by_the_class() {
    struct Row {
        case: &'static str,
        class: i32,
        line: i32,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "BUsesMana 0: stamina", class: WARRIOR, line: REASON_NO_STAMINA },
        Row { case: "BUsesMana 1: mana", class: MAGE, line: REASON_NO_MANA },
        Row { case: "BUsesMana 5: mana", class: 3, line: REASON_NO_MANA },
        Row { case: "no cla_data value: stamina", class: 4, line: REASON_NO_STAMINA },
    ];
    let class_rows = TableRows::default()
        .int(3, "BUsesMana", WARRIOR, 0)
        .int(3, "BUsesMana", 3, 5)
        .with(&USE_ROWS);
    for row in rows {
        let (mut w, c) = alone();
        stored_mana(&mut w, c, 1.0);
        of_class(&mut w, c, row.class);
        let answer = gate_with(&mut w, &class_rows, c, COSTLY, "").map_err(|r| r.reason);
        assert_eq!(answer, Err(Some(row.line)), "{}", row.case);
    }
    assert!(!uses_mana(&crate::game::NoTables, MAGE), "no table read: stamina");
}

/// When several of the gate's tests fail, the gate shall immediately answer the first in this order: ability 0, a
/// listed mode (passing), an effect, the cost, the conditions, the cooldown, the conjure. [CanUseAbility 0x0071CE90:
/// 0x0071CED6, 0x0071CF9C, 0x0071CFC3, 0x0071D0B3, 0x0071D108, 0x0071D126, 0x0071D166]
#[test]
fn the_gate_answers_the_first_failing_test_in_its_order() {
    /// What pays the ability's 50: nothing (10 of mana), Blood Magic on, or 50 of mana.
    #[derive(Clone, Copy)]
    enum Cost {
        Unpaid,
        BloodMagic,
        Paid,
    }
    struct Row {
        case: &'static str,
        ability: i32,
        listed: bool,
        effect: bool,
        cost: Cost,
        bow: bool,
        cooling: bool,
        conjuring: Option<i32>,
        answer: Result<Option<i32>, Option<i32>>,
    }
    use Cost::{BloodMagic, Paid, Unpaid};
    #[rustfmt::skip]
    let rows = [
        Row { case: "ability 0: no line", ability: 0, listed: false, effect: false, cost: Paid, bow: true, cooling: false, conjuring: None, answer: Err(None) },
        Row { case: "every test failing, the mode listed: passes", ability: RANGED, listed: true, effect: true, cost: Unpaid, bow: false, cooling: true, conjuring: Some(RANGED), answer: Ok(None) },
        Row { case: "every test failing: the effect", ability: RANGED, listed: false, effect: true, cost: Unpaid, bow: false, cooling: true, conjuring: Some(RANGED), answer: Err(Some(REASON_DISABLED)) },
        Row { case: "no effect: the cost", ability: RANGED, listed: false, effect: false, cost: Unpaid, bow: false, cooling: true, conjuring: Some(RANGED), answer: Err(Some(REASON_NO_MANA)) },
        Row { case: "Blood Magic on: the conditions", ability: RANGED, listed: false, effect: false, cost: BloodMagic, bow: false, cooling: true, conjuring: Some(RANGED), answer: Err(Some(REASON_RANGED)) },
        Row { case: "paid: the conditions before the cooldown", ability: RANGED, listed: false, effect: false, cost: Paid, bow: false, cooling: true, conjuring: Some(RANGED), answer: Err(Some(REASON_RANGED)) },
        Row { case: "a bow: the cooldown, no line", ability: RANGED, listed: false, effect: false, cost: Paid, bow: true, cooling: true, conjuring: Some(RANGED), answer: Err(None) },
        Row { case: "no cooldown: this ability's conjure", ability: RANGED, listed: false, effect: false, cost: Paid, bow: true, cooling: false, conjuring: Some(RANGED), answer: Err(Some(REASON_CASTING)) },
        Row { case: "another ability's conjure: passes", ability: RANGED, listed: false, effect: false, cost: Paid, bow: true, cooling: false, conjuring: Some(USE_SPELL), answer: Ok(None) },
        Row { case: "nothing failing, not held: passes", ability: RANGED, listed: false, effect: false, cost: Paid, bow: true, cooling: false, conjuring: None, answer: Ok(None) },
    ];
    let costly = TableRows::default().float(1, "Cost", RANGED, 50.0).with(&USE_ROWS);
    for row in rows {
        let (mut w, c) = alone();
        of_class(&mut w, c, MAGE);
        let mut on = Vec::new();
        if row.listed {
            on.push(row.ability);
        }
        match row.cost {
            Unpaid => stored_mana(&mut w, c, 10.0),
            BloodMagic => {
                stored_mana(&mut w, c, 10.0);
                on.push(BLOOD_MAGIC);
            }
            Paid => stored_mana(&mut w, c, 50.0),
        }
        in_modes(&mut w, c, &on);
        if row.effect {
            flagged(&mut w, c, FLAG_DISABLE_INPUT, false);
        }
        if row.bow {
            owned_item(&mut w, c, BOW, -1, "bow", Some(SLOT_MAIN));
        }
        if row.cooling {
            cool(&mut w, c, row.ability, "");
        }
        if let Some(ability) = row.conjuring {
            conjuring(&mut w, c, ability);
        }
        let answer = gate_with(&mut w, &costly, c, row.ability, "").map_err(|r| r.reason);
        assert_eq!(answer, row.answer, "{}", row.case);
    }
}

/// When the gate weighs a cost, it shall immediately refuse it only when Cost x (1 + fatigue's modifier / 100), as a
/// float, is above mana's current, an equal cost passing and fatigue's base not counted. [CanUseAbility 0x0071CE90:
/// 0x0071CFEB..0x0071D06D, TEST AH,0x41 at 0x0071D0B0]
#[test]
fn a_cost_with_fatigue_refuses_only_above_the_current() {
    /// The float just above 5 x 1.07 as the exe computes it (11219764 / 2^21).
    const JUST_OVER: f32 = 11_219_764.0 / 2_097_152.0;
    struct Row {
        case: &'static str,
        fatigue_base: f32,
        fatigue_modifier: f32,
        mana: f32,
        passes: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "5 against 5: an equal cost passes", fatigue_base: 0.0, fatigue_modifier: 0.0, mana: 5.0, passes: true },
        Row { case: "5 x 1.07 against the float above it", fatigue_base: 0.0, fatigue_modifier: 7.0, mana: JUST_OVER, passes: true },
        Row { case: "5 x 1.07 against 5.35 as stored", fatigue_base: 0.0, fatigue_modifier: 7.0, mana: 5.35, passes: false },
        Row { case: "fatigue's base not counted", fatigue_base: 50.0, fatigue_modifier: 0.0, mana: 5.0, passes: true },
        Row { case: "fatigue's modifier 50: 7.5 against 5", fatigue_base: 0.0, fatigue_modifier: 50.0, mana: 5.0, passes: false },
    ];
    for row in rows {
        let (mut w, c) = alone();
        fatigued(&mut w, c, row.fatigue_base, row.fatigue_modifier);
        stored_mana(&mut w, c, row.mana);
        let expected = if row.passes {
            Ok(None)
        } else {
            Err(Some(REASON_NO_STAMINA))
        };
        assert_eq!(gate(&mut w, c, COSTS_FIVE, ""), expected, "{}", row.case);
    }
}

/// When the gate reads a cooldown, it shall immediately look under the empty tag for an ability not an item's, under
/// the tag asked (no case) for an item's, time left refusing with -1 and no line. [CanUseAbility 0x0071CE90:
/// 0x0071CF08, 0x0071D112, 0x0071D126; CooldownManager::Find 0x0071C250; ForScript_GetRemainingCooldown 0x0071CE60]
#[test]
fn the_cooldown_is_read_under_the_empty_tag_or_the_items_tag() {
    struct Row {
        case: &'static str,
        ability: i32,
        cooling: &'static str,
        asked: &'static str,
        refused: bool,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "a spell cooling, asked as it is", ability: USE_SPELL, cooling: "", asked: "", refused: true },
        Row { case: "a spell cooling under a tag, asked with it: the empty tag read", ability: USE_SPELL, cooling: "slot_tag", asked: "slot_tag", refused: false },
        Row { case: "a spell cooling, asked with a tag: the empty tag read", ability: USE_SPELL, cooling: "", asked: "slot_tag", refused: true },
        Row { case: "a spell cooling under another tag", ability: USE_SPELL, cooling: "other", asked: "", refused: false },
        Row { case: "an item's cooling under no tag, asked with its tag", ability: ITEM_ABILITY, cooling: "", asked: "potion", refused: false },
        Row { case: "an item's cooling under its tag, asked without case", ability: ITEM_ABILITY, cooling: "potion", asked: "POTION", refused: true },
    ];
    for row in rows {
        let (mut w, c) = alone();
        listed(&mut w, c, AbilityType::Talent, row.ability);
        cool(&mut w, c, row.ability, row.cooling);
        match gate_with(&mut w, &use_rows(), c, row.ability, row.asked) {
            Err(refusal) if row.refused => assert_eq!(
                (refusal.reason, refusal.status),
                (None, crate::game::combat::attack::FAILED),
                "{}",
                row.case
            ),
            other => assert_eq!(other.map_err(|r| r.reason), Ok(None), "{}", row.case),
        }
    }
}

/// When the gate asks for an item ability's source, it shall immediately count the creature's own list outside the pool
/// and, in it, an instance of the tag holding an item (the one given, if any). [HasAbilitySource 0x0071C0A0:
/// 0x0071C0A8, HasAbility at 0x0071C0B8; HasItemAbilitySource 0x0062AA20: 0x0062AA46, 0x0062AA55, 0x0062AA61;
/// CanUseAbility 0x0071CF19, 0x0071CF20]
#[test]
fn an_item_abilitys_source_is_the_list_outside_the_pool_and_an_instance_in_it() {
    /// The pool member's instance: none, one holding item [`HELD`], one holding no item.
    #[derive(Clone, Copy, PartialEq)]
    enum Instance {
        None,
        Holding,
        Empty,
    }
    struct Row {
        case: &'static str,
        in_pool: bool,
        own_list: bool,
        instance: Instance,
        asked: &'static str,
        given: Option<u32>,
        source: bool,
    }
    /// The item an instance holds, and another.
    const HELD: u32 = 5;
    const OTHER: u32 = 6;
    #[rustfmt::skip]
    let rows = [
        Row { case: "outside: not in its list", in_pool: false, own_list: false, instance: Instance::None, asked: "", given: None, source: false },
        Row { case: "outside: in its list, any tag", in_pool: false, own_list: true, instance: Instance::None, asked: "any_tag", given: None, source: true },
        Row { case: "outside: the given item not asked", in_pool: false, own_list: true, instance: Instance::None, asked: "t", given: Some(OTHER), source: true },
        Row { case: "in the pool: an instance holding an item, its list not asked", in_pool: true, own_list: false, instance: Instance::Holding, asked: "potion_a", given: None, source: true },
        Row { case: "in the pool: the instance's item given", in_pool: true, own_list: false, instance: Instance::Holding, asked: "potion_a", given: Some(HELD), source: true },
        Row { case: "in the pool: another item given", in_pool: true, own_list: false, instance: Instance::Holding, asked: "potion_a", given: Some(OTHER), source: false },
        Row { case: "in the pool: no instance of the tag, though listed", in_pool: true, own_list: true, instance: Instance::Holding, asked: "potion_b", given: None, source: false },
        Row { case: "in the pool: an instance holding no item", in_pool: true, own_list: true, instance: Instance::Empty, asked: "potion_a", given: None, source: false },
    ];
    for row in rows {
        let (mut w, c) = alone();
        if row.in_pool {
            follower(&mut w, c, 1);
        }
        if row.own_list {
            listed(&mut w, c, AbilityType::Talent, ITEM_ABILITY);
        }
        match row.instance {
            Instance::None => {}
            Instance::Holding => item_instance(&mut w, c, ITEM_ABILITY, "potion_a", HELD),
            Instance::Empty => item_instance(&mut w, c, ITEM_ABILITY, "potion_a", OBJECT_INVALID),
        }
        assert_eq!(
            has_ability_source(&w, c, ITEM_ABILITY, row.asked, row.given),
            row.source,
            "{}",
            row.case
        );
        if !row.source && row.given.is_none() {
            assert_eq!(
                gate(&mut w, c, ITEM_ABILITY, row.asked),
                Err(Some(REASON_NO_ITEM)),
                "{}: refused",
                row.case
            );
        }
        if row.in_pool && row.instance == Instance::Holding {
            assert!(
                !has_ability_source(&w, c, ITEM_ABILITY + 1, "potion_a", None),
                "{}: another ability",
                row.case
            );
        }
    }
}

/// When a pool member's item ability has a source, the gate shall immediately refuse it with line 0 unless its own
/// instance of the tag (no tag: the first) holds an item it may use, not damaged or gone. [CanUseItem 0x0062AA80:
/// GetInstanceList(4) at 0x0062AA96, FindInList at 0x0062AAAA, 0x0062AAB1..0x0062AAD1; CanUseAbility 0x0071CF58]
#[test]
fn a_pool_members_item_ability_needs_its_instances_item_usable() {
    /// What an instance's SourceItem is.
    #[derive(Clone, Copy)]
    enum Source {
        Sound,
        Damaged,
        Gone,
        NotAnItem,
    }
    /// Whose instances they are: the asking member's, or only another member's.
    #[derive(Clone, Copy, PartialEq)]
    enum Whose {
        Own,
        Another,
    }
    struct Row {
        case: &'static str,
        first: Source,
        second: Option<Source>,
        whose: Whose,
        spare_of_tag: bool,
        asked: &'static str,
        answer: Result<Option<i32>, Option<i32>>,
    }
    use Source::{Damaged, Gone, NotAnItem, Sound};
    #[rustfmt::skip]
    let rows = [
        Row { case: "a sound item: passes", first: Sound, second: None, whose: Whose::Own, spare_of_tag: false, asked: "a", answer: Ok(None) },
        Row { case: "another tag: no source", first: Sound, second: None, whose: Whose::Own, spare_of_tag: false, asked: "other", answer: Err(Some(REASON_NO_ITEM)) },
        Row { case: "damaged", first: Damaged, second: None, whose: Whose::Own, spare_of_tag: false, asked: "a", answer: Err(Some(0)) },
        Row { case: "gone", first: Gone, second: None, whose: Whose::Own, spare_of_tag: false, asked: "a", answer: Err(Some(0)) },
        Row { case: "a creature, no item", first: NotAnItem, second: None, whose: Whose::Own, spare_of_tag: false, asked: "a", answer: Err(Some(0)) },
        Row { case: "only another member's instance", first: Sound, second: None, whose: Whose::Another, spare_of_tag: false, asked: "a", answer: Err(Some(REASON_NO_ITEM)) },
        Row { case: "no tag: the first instance, damaged", first: Damaged, second: Some(Sound), whose: Whose::Own, spare_of_tag: false, asked: "", answer: Err(Some(0)) },
        Row { case: "the second's tag, without case", first: Damaged, second: Some(Sound), whose: Whose::Own, spare_of_tag: false, asked: "B", answer: Ok(None) },
        Row { case: "the instance's item damaged, a sound one of the tag beside it", first: Damaged, second: None, whose: Whose::Own, spare_of_tag: true, asked: "a", answer: Err(Some(0)) },
    ];
    for row in rows {
        let (mut w, area) = world();
        let c = living(&mut w, area);
        let other = living(&mut w, area);
        follower(&mut w, c, 1);
        follower(&mut w, other, 1);
        let holder = if row.whose == Whose::Own { c } else { other };
        for (tag, source) in [("a", Some(row.first)), ("b", row.second)] {
            let Some(source) = source else { continue };
            let item = match source {
                NotAnItem => living(&mut w, area),
                _ => owned_item(&mut w, holder, 1, ITEM_ABILITY, tag, None),
            };
            match source {
                Damaged => damaged(&mut w, item),
                Gone => {
                    w.destroy(item);
                }
                Sound | NotAnItem => {}
            }
            item_instance(&mut w, holder, ITEM_ABILITY, tag, item);
        }
        if row.spare_of_tag {
            owned_item(&mut w, c, 1, ITEM_ABILITY, "a", None);
        }
        assert_eq!(gate(&mut w, c, ITEM_ABILITY, row.asked), row.answer, "{}", row.case);
    }
}

/// When the use conditions are met or refused, the gate shall immediately pass with or refuse with the line they left
/// written, a cooldown after them refusing with that line. [ForScript_CanUseConditionedAbility 0x0071C310: 0x0071C41D,
/// 0x0071C43C, 0x0071C47A, 0x0071C4A4; CanUseAbility 0x0071D0F8, 0x0071D108, 0x0071D126]
#[test]
fn the_gate_carries_the_line_the_conditions_wrote() {
    struct Row {
        case: &'static str,
        ability: i32,
        main: Option<i32>,
        off: Option<i32>,
        appearance: i32,
        cooling: bool,
        answer: Result<Option<i32>, Option<i32>>,
    }
    #[rustfmt::skip]
    let rows = [
        Row { case: "ranged failing, cooling: the conditions' line", ability: RANGED, main: None, off: None, appearance: 0, cooling: true, answer: Err(Some(REASON_RANGED)) },
        Row { case: "melee failed, shield passed: passes with melee's line", ability: MELEE_SHIELD, main: Some(STAFF), off: Some(A_SHIELD), appearance: 0, cooling: false, answer: Ok(Some(REASON_MELEE)) },
        Row { case: "the same, cooling: refused with melee's line", ability: MELEE_SHIELD, main: Some(STAFF), off: Some(A_SHIELD), appearance: 0, cooling: true, answer: Err(Some(REASON_MELEE)) },
        Row { case: "shield failed, two-handed passed: shield's line", ability: SHIELD_TWO_HANDED, main: Some(GREATSWORD), off: None, appearance: 0, cooling: false, answer: Ok(Some(REASON_SHIELD)) },
        Row { case: "a bow: no line", ability: RANGED, main: Some(BOW), off: None, appearance: 0, cooling: false, answer: Ok(None) },
        Row { case: "two swords for dual: no line", ability: DUAL, main: Some(SWORD), off: Some(SWORD), appearance: 0, cooling: false, answer: Ok(None) },
        Row { case: "the appearance's group met", ability: GROUP, main: None, off: None, appearance: 7, cooling: false, answer: Ok(None) },
        Row { case: "the appearance's group not met: its line", ability: GROUP, main: None, off: None, appearance: 0, cooling: false, answer: Err(Some(REASON_APPEARANCE_GROUP)) },
    ];
    for row in rows {
        let (mut w, c) = alone();
        for (slot, base) in [(SLOT_MAIN, row.main), (SLOT_OFFHAND, row.off)] {
            if let Some(base) = base {
                owned_item(&mut w, c, base, -1, "w", Some(slot));
            }
        }
        of_appearance(&mut w, c, row.appearance);
        if row.cooling {
            cool(&mut w, c, row.ability, "");
        }
        assert_eq!(gate(&mut w, c, row.ability, ""), row.answer, "{}", row.case);
    }
}

/// CanUseAbility (0x0071CE90) checks front types 7 and 37. UseAbility (0x007A7440) appends 37 for CastAnim.
#[test]
fn proof_ability_gate_during_cast_clip() {
    use crate::game::carry_out::sub_actions::{Entry, SubAction};
    use crate::game::cast::Impacts;
    use crate::game::cast::use_ability::{UseAbility, UseStep};

    let (mut w, c) = alone();
    using(&mut w, c, USE_SPELL, OBJECT_INVALID);
    let phase = CastPhase::Cast {
        impacts: Impacts::at([0.5]),
        until: 1.0,
        then: None,
    };
    let mut state = use_state(
        w.orders(c).unwrap().current.as_ref().unwrap().id,
        USE_SPELL,
        OBJECT_INVALID,
        phase,
    );
    state.row.cast_anim = 246;
    let step = UseAbility {
        step: UseStep::Cast,
        casting: state,
    };
    let entry = Entry::new(SubAction::Use(Box::new(step)), true);
    w.orders_mut(c).unwrap().sub_actions.push(entry);
    assert_eq!(gate(&mut w, c, USE_SPELL, ""), Err(Some(REASON_CASTING)));
}
