//! The use of an ability, its contracts: whether a creature may use it (`CCCreatureStats::CanUseAbility` 0x0071CE90, with
//! `HasAbilitySource` 0x0071C0A0, `CreatureAbilities::CanUseItem` 0x0062AA80 and the use conditions
//! `ForScript_CanUseConditionedAbility` 0x0071C310), what the command's builder makes of the use (`Commands::UseAbilityStart`
//! 0x00743F50), its conjure (`CSSubActionHandler::Conjure` 0x007A66A0) and its use (`CSSubActionHandler::UseAbility`
//! 0x007A7440), and the engine event a save can hold for a creature (`CCCreature::EventHandler` 0x006A25C0).

mod common;

use paragon_core::script_commands::{
    GET_CURRENT_EVENT, GET_EVENT_OBJECT, HAS_ABILITY, REMOVE_ABILITY, SET_LOCAL_OBJECT, UNEQUIP_ITEM,
};
use std::sync::Arc;

use common::world;
use paragon_core::{
    AbilityRow, Data, EffectData, Functions, Holding, ItemData, ItemInstance, ItemTemplate, NOT_A_CREATURE,
    OBJECT_INVALID, ObjectType, Op, REASON_CASTING, REASON_DISABLED, REASON_NO_ITEM, REASON_NO_MANA, Refusal,
    SUBACTION_APPROACH_MELEE, SUBACTION_APPROACH_OBJECT, SUBACTION_APPROACH_POINT, SUBACTION_TURN_OBJECT,
    SUBACTION_TURN_POINT, SavedItem, Script, Scripts, UseMoves, Value, World, add_conjure_effect, approach_kind,
    can_use_ability, cast_impact, cast_start, check_use_why, conjure_disabled, conjure_effect_ms, conjure_first_run,
    conjure_seconds, conjure_speed, has_ability_source, remove_visual_effects, restore_item, set_follower_state,
    start_held_visual_effect, target_valid, turn_kind, use_moves, use_target,
};

/// A spell (type 2, hostile or ground, Range 1, a conjure of anim row 40 and its visual 12), an item ability (type 4), a
/// talent asking melee and shield, one asking shield and two-handed, one asking ranged, dual, the appearance group, the
/// class or the mode, and one costing 50; apr_base appearances 5 (`DefaultEffectFlags` 1), 6 (2) and 7 (group 2); bitm_base
/// 2 a sword (Type 2), 3 a shield, 5 a staff, 6 a bow, 7 a two-handed sword (`EquippableSlots` 1).
struct Rows;

const SPELL: i32 = 10;
const ITEM: i32 = 20;
const MELEE_SHIELD: i32 = 30;
const SHIELD_TWO_HANDED: i32 = 31;
const RANGED: i32 = 32;
const DUAL: i32 = 33;
const GROUP: i32 = 34;
const WARRIOR_ONLY: i32 = 35;
const MODE: i32 = 36;
const COSTLY: i32 = 37;
const SUSTAINED: i32 = 38;

impl Data for Rows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (1, "AbilityType", SPELL) => Some(2),
            (1, "AbilityType", ITEM) => Some(4),
            (1, "AbilityType", 30..=38) => Some(1),
            (1, "TargetType", SPELL | ITEM) => Some(0x24),
            (1, "TargetType", 30..=38) => Some(4),
            (1, "Range", SPELL) => Some(1),
            (1, "Range", _) => Some(0),
            (1, "ConjureAnim", SPELL) => Some(40),
            (1, "ConjureVFX", SPELL) => Some(12),
            (1, "Conditions", MELEE_SHIELD) => Some(0x1 | 0x2),
            (1, "Conditions", SHIELD_TWO_HANDED) => Some(0x2 | 0x80),
            (1, "Conditions", RANGED) => Some(0x4),
            (1, "Conditions", DUAL) => Some(0x40),
            (1, "Conditions", GROUP) => Some(0x100),
            (1, "Condition_AppGroup", GROUP) => Some(2),
            (1, "Conditions", WARRIOR_ONLY) => Some(0x800),
            (1, "Conditions", MODE) => Some(0x10),
            (1, "Condition_Mode", MODE) => Some(SUSTAINED),
            (2, "DefaultEffectFlags", 5) => Some(1),
            (2, "DefaultEffectFlags", 6) => Some(2),
            (2, "AppearanceRestrictionGroup", 7) => Some(2),
            (3, "BUsesMana", 2) => Some(1),
            (6, "Type", 2 | 7) => Some(2),
            (6, "Type", 3) => Some(3),
            (6, "Type", 5) => Some(5),
            (6, "Type", 6) => Some(6),
            (6, "EquippableSlots", 7) => Some(1),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (1, "Cost", COSTLY) => Some(50.0),
            _ => None,
        }
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
}

/// properties.gda's value kinds: BASE (the class, property 27) and CURRENT (mana, property 8).
const BASE: i32 = 2;
const CURRENT: i32 = 3;

/// A creature in `area`, alive (health 10).
fn creature(w: &mut World, area: u32) -> u32 {
    let c = common::creature(w, area, 0, [0.0; 3]);
    common::set_health(w, c, 10.0);
    c
}

/// An item of `base` with `ability`, tagged `tag`, owned by `owner`, worn in `slot` where one is given.
fn item(w: &mut World, owner: u32, base: i32, ability: i32, tag: &str, slot: Option<i32>) -> u32 {
    let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, [0.0; 3]);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: base,
        stack: 1,
        ..Default::default()
    });
    data.ability = ability;
    data.owner = owner;
    w.get_mut(i).unwrap().item = Some(data);
    if let Some(slot) = slot {
        w.get_mut(owner).unwrap().equipped.insert(slot, i);
    }
    i
}

/// An effect on `o` whose flags are `flags`.
fn flags(w: &mut World, o: u32, flags: i32) {
    w.get_mut(o).unwrap().effects.push(EffectData {
        kind: 1000,
        flags,
        ..Default::default()
    });
}

/// `CanUseAbility` as the quickbar and the order ask it: the reason left written, or the refusal.
fn can_use(w: &mut World, caster: u32, ability: i32, tag: &str) -> Result<Option<i32>, Refusal> {
    let mut f = Functions::new(w);
    f.data = Some(&Rows);
    can_use_ability(&mut f, caster, ability, tag, None)
}

fn reason(r: Result<Option<i32>, Refusal>) -> Result<Option<i32>, Option<i32>> {
    r.map_err(|r| r.reason)
}

/// `CanUseAbility` (0x0071CE90) asks no creature whether it has a non-item ability: type != 4 jumps to the modal test
/// (0x0071CEF9), so a script's UseAbility or a slot of an ability the creature lacks is not refused for that. Ability 0
/// is refused with nothing written (0x0071CED6).
#[test]
fn can_use_ability_0x0071ce90_does_not_ask_for_a_non_item_ability_had() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    assert!(!w.get(c).unwrap().abilities.contains(&SPELL));
    assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Ok(None));
    assert_eq!(reason(can_use(&mut w, c, 0, "")), Err(None));
}

/// An ability with no abi_base row is of type 0 (`GetAbilityType` answers 0, read at 0x0071CEDB) and costs 0: it passes,
/// and the type-0 bit of the disable test (`(4 << 0 | 0x80) & flags`, 0x0071CFC3) is `EFFECT_FLAG_DISABLE_COMBAT`, 4.
#[test]
fn can_use_ability_0x0071ce90_an_ability_without_a_row_is_type_0() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    assert_eq!(reason(can_use(&mut w, c, 999, "")), Ok(None));
    flags(&mut w, c, paragon_core::FLAG_DISABLE_COMBAT);
    assert_eq!(reason(can_use(&mut w, c, 999, "")), Err(Some(REASON_DISABLED)));
    // A spell's bit is not combat's.
    assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Ok(None));
}

/// A creature with no party data asks its own ability list for an item ability (`HasAbilitySource` 0x0071C0A0: partyData
/// null at 0x0071C0A8, `HasAbility` at 0x0071C0B8), the tag not asked, and no item test follows (0x0071CF4C): it uses an
/// item ability it has without holding the item (0x0071CF19), and is refused one it lacks, "You no longer have this item"
/// (0x0071CF20).
#[test]
fn has_ability_source_0x0071c0a0_outside_the_party_is_the_creatures_own_list() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    assert!(!has_ability_source(&w, c, ITEM, "", None));
    assert_eq!(reason(can_use(&mut w, c, ITEM, "")), Err(Some(REASON_NO_ITEM)));
    w.get_mut(c).unwrap().abilities.add_ability(ITEM);
    assert!(has_ability_source(&w, c, ITEM, "any_tag", None));
    assert_eq!(reason(can_use(&mut w, c, ITEM, "any_tag")), Ok(None));
}

/// A pool member asks its item-ability instances: one whose item is −1 is no source (`HasItemAbilitySource` 0x0062AA20, the
/// test at 0x0071C0AA's callee), whatever its own ability list holds.
#[test]
fn has_ability_source_0x0071c0a0_an_instance_with_no_item_is_no_source() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    set_follower_state(&mut w, c, 1);
    assert!(paragon_core::in_pool(&w, c));
    w.get_mut(c).unwrap().abilities.add_ability(ITEM);
    let instance = ItemInstance {
        ability: ITEM,
        tag: "gen_im_potion".into(),
        item: OBJECT_INVALID,
    };
    w.party_state.item_abilities.insert(c, vec![instance]);
    assert!(!has_ability_source(&w, c, ITEM, "gen_im_potion", None));
    assert_eq!(
        reason(can_use(&mut w, c, ITEM, "gen_im_potion")),
        Err(Some(REASON_NO_ITEM))
    );
}

/// For a creature with party data, an item ability's source must also be usable: the instance for the ability and tag
/// (`FindInList`, 0x0062AAB1), its item there (`GetItemById`, 0x0062AACC) and `ForScript_CanUseItem` on it (returned at
/// 0x0062AAD1), else refused with reason 0 (0x0071CF58 after 0x0071CF5F): a damaged item, or an instance whose item is gone.
#[test]
fn party_can_use_item_0x0062aa80_refuses_an_item_the_creature_may_not_use() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    set_follower_state(&mut w, c, 1);
    let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
    let instance = ItemInstance {
        ability: ITEM,
        tag: "gen_im_potion".into(),
        item: potion,
    };
    w.party_state.item_abilities.insert(c, vec![instance]);
    assert_eq!(reason(can_use(&mut w, c, ITEM, "gen_im_potion")), Ok(None));
    // Another tag has no instance: no source.
    assert_eq!(reason(can_use(&mut w, c, ITEM, "other")), Err(Some(REASON_NO_ITEM)));
    w.get_mut(potion).unwrap().item.as_mut().unwrap().damaged = true;
    assert_eq!(reason(can_use(&mut w, c, ITEM, "gen_im_potion")), Err(Some(0)));
    w.destroy(potion);
    w.party_state.item_abilities.insert(
        c,
        vec![ItemInstance {
            ability: ITEM,
            tag: "gen_im_potion".into(),
            item: potion,
        }],
    );
    assert_eq!(reason(can_use(&mut w, c, ITEM, "gen_im_potion")), Err(Some(0)));
}

/// The use conditions write each failed weapon test's reason through the pointer at once (melee 0x0071C41D after
/// 0x0071C41B, shield 0x0071C43C after 0x0071C43A, dual after 0x0071C458), and a later test that passes does not take it
/// back: the last flag decides (0x0071C4A4) or a two-handed weapon passes them all (0x0071C47A). So an ability that passes
/// keeps the stray reason, and CanUseAbility's cooldown (0x0071D126), which writes nothing, is refused with it.
#[test]
fn use_conditions_0x0071c310_a_failed_weapon_test_leaves_its_reason() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    // A staff (no melee weapon, and the main hand not empty) and a shield: melee fails, shield passes.
    item(&mut w, c, 5, -1, "staff", Some(0));
    item(&mut w, c, 3, -1, "shield", Some(1));
    assert_eq!(
        reason(can_use(&mut w, c, MELEE_SHIELD, "")),
        Ok(Some(paragon_core::REASON_MELEE))
    );
    w.now = 1.0;
    w.get_mut(c)
        .unwrap()
        .creature
        .cooldowns
        .insert((MELEE_SHIELD, String::new()), 5.0);
    assert_eq!(
        reason(can_use(&mut w, c, MELEE_SHIELD, "")),
        Err(Some(paragon_core::REASON_MELEE))
    );
    // A two-handed sword and an empty off hand: shield fails, two-handed passes.
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    item(&mut w, c, 7, -1, "greatsword", Some(0));
    assert_eq!(
        reason(can_use(&mut w, c, SHIELD_TWO_HANDED, "")),
        Ok(Some(paragon_core::REASON_SHIELD))
    );
}

/// Each condition's own refusal, in the exe's order (0x0071C310): ranged decides alone (0x0071C3CA, 0x0071C3E0); dual needs
/// a melee weapon in both hands (0x0071C445, 0x0071C44A, 0x0071C44E); two-handed fails at once without one (0x0071C462,
/// 0x0071C467, 0x0071C486); the appearance group (0x0071C4B8, 0x0071C4E1, 0x0071C4EB, 0x0071C4F6, 0x0071C4FA); the class
/// (a warrior's bit 0x800, 0x0071C526, 0x0071C536, 0x0071C540, 0x0071C544; a mage 0x0071C566, 0x0071C570, 0x0071C574; a
/// rogue 0x0071C596, 0x0071C5A0, 0x0071C5A4); the mode, its Condition_Mode active (0x0071C5C1, 0x0071C5E5, 0x0071C5ED,
/// 0x0071C5F9, 0x0071C5FD). No condition asked passes (0x0071C35A, 0x0071C36D), as do the hands' empty reads (0x0071C3AD,
/// 0x0071C3B8) and the melee tests (0x0071C3FB, 0x0071C400, 0x0071C405, 0x0071C409, 0x0071C417, 0x0071C42C, 0x0071C436).
#[test]
fn use_conditions_0x0071c310_each_condition_refuses_with_its_reason() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    assert_eq!(
        reason(can_use(&mut w, c, RANGED, "")),
        Err(Some(paragon_core::REASON_RANGED))
    );
    assert_eq!(
        reason(can_use(&mut w, c, DUAL, "")),
        Err(Some(paragon_core::REASON_DUAL))
    );
    assert_eq!(
        reason(can_use(&mut w, c, SHIELD_TWO_HANDED, "")),
        Err(Some(paragon_core::REASON_TWO_HANDED))
    );
    assert_eq!(
        reason(can_use(&mut w, c, GROUP, "")),
        Err(Some(paragon_core::REASON_APPEARANCE_GROUP))
    );
    // Mode: Condition_Mode not active.
    assert_eq!(
        reason(can_use(&mut w, c, MODE, "")),
        Err(Some(paragon_core::REASON_MODE))
    );
    w.get_mut(c).unwrap().creature.modal.push(SUSTAINED);
    assert_eq!(reason(can_use(&mut w, c, MODE, "")), Ok(None));
    // Class: a mage (2) is refused a warrior's ability, 0x5D8C0; a warrior (1) may.
    w.get_mut(c).unwrap().properties.insert((27, BASE), 2.0);
    assert_eq!(reason(can_use(&mut w, c, WARRIOR_ONLY, "")), Err(Some(0x5D8C0)));
    w.get_mut(c).unwrap().properties.insert((27, BASE), 1.0);
    assert_eq!(reason(can_use(&mut w, c, WARRIOR_ONLY, "")), Ok(None));
    // A bow, both swords, the appearance's group.
    item(&mut w, c, 6, -1, "bow", Some(0));
    assert_eq!(reason(can_use(&mut w, c, RANGED, "")), Ok(None));
    item(&mut w, c, 2, -1, "sword", Some(0));
    item(&mut w, c, 2, -1, "sword2", Some(1));
    assert_eq!(reason(can_use(&mut w, c, DUAL, "")), Ok(None));
    w.get_mut(c).unwrap().appearance = 7;
    assert_eq!(reason(can_use(&mut w, c, GROUP, "")), Ok(None));
}

/// CanUseAbility's order after the item test (0x0071CE90): an active modal ability is usable at once (0x0071CF9C); a
/// disabling effect (0x0071CFC3, 0x0071CFCB); the cost against property 8, fatigue (41) raising it (0x0071D017, 0x0071D024,
/// 0x0071D030, 0x0071D071, 0x0071D07E, 0x0071D088, 0x0071D0B3), Blood Magic excusing it (0x0071D0CF), mana or stamina by
/// the class (0x0071D0D7); the conditions (0x0071D108); the cooldown (0x0071D126); conjuring this ability (0x0071D136,
/// 0x0071D13C, 0x0071D143, 0x0071D150, 0x0071D15D, 0x0071D162, 0x0071D166). The item test's tag is copied where one is
/// given (0x0071CF01) and its reasons written where a pointer is (0x0071CF28, 0x0071CF67).
#[test]
fn can_use_ability_0x0071ce90_its_tests_in_order() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    // A mage with 10 mana: Costly (50) is refused for its mana; Blood Magic (10700) excuses it.
    w.get_mut(c).unwrap().properties.insert((27, BASE), 2.0);
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((paragon_core::MANA_STAMINA, CURRENT), 10.0);
    assert_eq!(reason(can_use(&mut w, c, COSTLY, "")), Err(Some(REASON_NO_MANA)));
    w.get_mut(c).unwrap().creature.modal.push(10_700);
    assert_eq!(reason(can_use(&mut w, c, COSTLY, "")), Ok(None));
    // An active modal ability is usable whatever its effects say.
    w.get_mut(c).unwrap().creature.modal.push(SPELL);
    flags(&mut w, c, paragon_core::FLAG_DISABLE_SPELLS);
    assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Ok(None));
    w.get_mut(c).unwrap().creature.modal.retain(|&a| a != SPELL);
    assert_eq!(reason(can_use(&mut w, c, SPELL, "")), Err(Some(REASON_DISABLED)));
    w.get_mut(c).unwrap().effects.clear();
    // Conjuring this ability already.
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    assert_eq!(
        can_use_ability(&mut f, c, SPELL, "", Some(SPELL)).map_err(|r| r.reason),
        Err(Some(REASON_CASTING))
    );
    assert_eq!(
        can_use_ability(&mut f, c, SPELL, "", Some(ITEM)).map_err(|r| r.reason),
        Ok(None)
    );
}

/// The builder's checks before CanUseAbility (0x00743F50): the caster there, alive and a creature (0x00743FA4, 0x00743FAC,
/// 0x00743FBC, 0x00743FCD); the row's AbilityType, TargetType and Range read (0x0074401F, 0x0074403F, 0x0074405F); for an
/// item ability (0x0074406E) object 1 or the item found by the tag (0x00744085, 0x007440BB), which must exist (0x0074413A);
/// then CanUseAbility, its refusal ending the build (0x0074416D).
#[test]
fn use_ability_start_0x00743f50_finds_the_item_before_can_use_ability() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    w.get_mut(c).unwrap().abilities.add_ability(ITEM);
    let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
    w.get_mut(c).unwrap().inventory.push(potion);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    assert_eq!(
        check_use_why(&mut f, c, ITEM, "", OBJECT_INVALID).map(|(_, i)| i),
        Ok(potion)
    );
    assert_eq!(check_use_why(&mut f, c, ITEM, "", potion).map(|(_, i)| i), Ok(potion));
    // The exe fetches a given item by its id alone (`GetItemById`, 0x0074413A): another's item is found as well.
    let other = creature(f.world, area);
    let theirs = item(f.world, other, 1, ITEM, "gen_im_potion", None);
    assert_eq!(check_use_why(&mut f, c, ITEM, "", theirs).map(|(_, i)| i), Ok(theirs));
    // `FindAbilityItem` (0x006A6400) called with its flag clear (0x007440A9): no item of the tag, so the first of the ability
    // is the one used (0x006A6487, 0x006A6489), a backpack's alone: a worn item of the ability is never found.
    assert_eq!(
        check_use_why(&mut f, c, ITEM, "other", OBJECT_INVALID).map(|(_, i)| i),
        Ok(potion)
    );
    let alone = creature(f.world, area);
    f.world.get_mut(alone).unwrap().abilities.add_ability(ITEM);
    item(f.world, alone, 1, ITEM, "worn_only", Some(0));
    assert!(check_use_why(&mut f, alone, ITEM, "", OBJECT_INVALID).is_err());
    // No row: no use, whatever CanUseAbility would say.
    assert!(check_use_why(&mut f, c, 999, "", OBJECT_INVALID).is_err());
    assert!(check_use_why(&mut f, c, SPELL, "", OBJECT_INVALID).is_ok());
    common::set_health(f.world, c, 0.0);
    assert!(
        check_use_why(&mut f, c, SPELL, "", OBJECT_INVALID).is_err(),
        "a dead caster"
    );
}

/// The builder reads the caster's effects' flags once (0x00743F50): no approach where bit 1 is set (`TEST AL, 1` at
/// 0x0074425D), so a creature that may not move (its appearance's `DefaultEffectFlags` among them) uses it from where it
/// stands; no turn where bit 2 is (0x00744483); neither for a use on itself (0x0074424A). The attack target is written for
/// another target only (0x007441FC).
#[test]
fn use_ability_start_0x00743f50_a_creature_that_may_not_move_or_turn_uses_it_where_it_is() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let t = creature(&mut w, area);
    let moves = |w: &World, target: u32| use_moves(w, Some(&Rows), c, target);
    assert_eq!(
        moves(&w, t),
        UseMoves {
            approach: true,
            turn: true
        }
    );
    assert_eq!(
        moves(&w, c),
        UseMoves {
            approach: false,
            turn: false
        }
    );
    w.get_mut(c).unwrap().appearance = 5;
    assert_eq!(
        moves(&w, t),
        UseMoves {
            approach: false,
            turn: true
        }
    );
    w.get_mut(c).unwrap().appearance = 6;
    assert_eq!(
        moves(&w, t),
        UseMoves {
            approach: true,
            turn: false
        }
    );
}

/// The conjure's length (0x00743F50, inside ConjureAnim != 0 at 0x007445D6): the loops of the loop clip count only where it
/// loops (`IsAnimationLooping`, 0x0074462A), and only above 0 (0x00744659); a command time T above 0 replaces them with the
/// start clip plus T (0x00744693). The clip's speed is the start clip over a shorter conjure with no loop clip (0x007446BC,
/// 0x007446C3, 0x007446C7), and the visual effect lasts the conjure over that speed, truncated.
#[test]
fn use_ability_start_0x00743f50_the_conjure_counts_a_loop_clip_that_loops() {
    assert_eq!(conjure_seconds(1.2, None, 2, -1.0), 0.0);
    assert!((conjure_seconds(1.2, Some(0.8), 2, -1.0) - 2.8).abs() < 1e-6);
    assert_eq!(conjure_seconds(1.2, Some(0.8), 0, -1.0), 0.0);
    assert!((conjure_seconds(1.2, None, 2, 0.5) - 1.7).abs() < 1e-6);
    // A start clip longer than the conjure, with no loop clip: played faster.
    assert!((conjure_speed(1.2, None, 0.5) - 2.4).abs() < 1e-6);
    assert_eq!(conjure_speed(1.2, Some(0.8), 0.5), 1.0);
    assert_eq!(conjure_speed(1.2, None, 2.0), 1.0);
    assert_eq!(conjure_speed(1.2, None, 0.0), 1.0);
    assert_eq!(conjure_effect_ms(0.5, 2.4), 208);
    assert_eq!(conjure_effect_ms(2.8, 1.0), 2800);
}

/// The conjure's visual effect enters the caster's effects as the use begins (`SEffectsHolder::AddEffect`, 0x0074479A),
/// for a ConjureVFX above 0 alone (0x007446DA), held (its engine flag and int 5, 0x00744775 and 0x00744780): scripts see it
/// from the command's start, and nothing is drawn until the conjure starts it.
#[test]
fn use_ability_start_0x00743f50_adds_the_held_conjure_effect_at_once() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    assert_eq!(add_conjure_effect(&mut f, c, 0, SPELL, 1000), 0);
    let id = add_conjure_effect(&mut f, c, 12, SPELL, 1500);
    assert_ne!(id, 0);
    let e = w
        .get(c)
        .unwrap()
        .effects
        .iter()
        .find(|e| e.id == id)
        .cloned()
        .expect("listed at once");
    assert_eq!(
        (e.kind, e.ability, e.duration),
        (paragon_core::TYPE_VISUAL_EFFECT, SPELL, 1.5)
    );
    assert!(e.held());
    assert_eq!(e.visual_row(), None, "held: not drawn");
    start_held_visual_effect(&mut w, c, id);
    let e = w.get(c).unwrap().effects.iter().find(|e| e.id == id).unwrap();
    assert_eq!(e.visual_row(), Some(12));
}

/// A target id that no longer resolves is a ground use at the command's vector 0 (`GetObjectById` null at 0x007441B0, as
/// for -1 at 0x007441AC): valid where the ability takes the ground (0x20); the target test then decides (0x007441F2, and
/// the self test 0x00744218).
#[test]
fn use_ability_start_0x00743f50_a_gone_target_is_a_ground_use() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let t = creature(&mut w, area);
    assert_eq!(use_target(&w, t), t);
    w.destroy(t);
    assert_eq!(use_target(&w, t), OBJECT_INVALID);
    assert!(target_valid(&w, c, use_target(&w, t), 0x24));
    assert!(!target_valid(&w, c, use_target(&w, t), 0x4));
}

/// `GetObjectById` (0x005D5BE0) answers null for an area, the module and the party (0x005D5C11), so a use-ability command whose
/// target id is one of them is a ground use (0x007441B0).
#[test]
fn get_object_by_id_0x005d5be0_gives_no_object_for_an_area_or_the_module() {
    let (w, area) = world();
    assert_eq!(use_target(&w, area), OBJECT_INVALID);
    assert_eq!(use_target(&w, w.module()), OBJECT_INVALID);
}

/// The conjure's first run (0x007A66A0): −8 for a disabling effect before anything (0x007A66DA); with no ConjureAnim done
/// and nothing started (0x007A6709); else its held effect started (0x007A671B) and the walk dropped (0x007A6728). Every
/// later run asks the effects again (0x007A66DA; the flag 0x007A66F5 and the ms 0x007A673B are the host's clip).
#[test]
fn conjure_0x007a66a0_drops_the_walk_and_fails_when_disabled() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let id = {
        let mut f = Functions::new(&mut w);
        f.data = Some(&Rows);
        add_conjure_effect(&mut f, c, 12, SPELL, 1500)
    };
    assert_eq!(conjure_first_run(&mut w, Some(&Rows), c, 2, 0, id), Ok(false));
    assert!(w.get(c).unwrap().effects.iter().any(|e| e.id == id && e.held()));
    assert_eq!(conjure_first_run(&mut w, Some(&Rows), c, 2, 40, id), Ok(true));
    assert!(w.get(c).unwrap().effects.iter().any(|e| e.id == id && !e.held()));
    assert!(!conjure_disabled(&w, Some(&Rows), c, 2));
    flags(&mut w, c, paragon_core::FLAG_DISABLE_SPELLS);
    assert!(conjure_disabled(&w, Some(&Rows), c, 2));
    assert_eq!(
        conjure_first_run(&mut w, Some(&Rows), c, 2, 40, id),
        Err(paragon_core::DISABLED)
    );
    // A talent's bit is not a spell's.
    assert!(!conjure_disabled(&w, Some(&Rows), c, 1));
}

/// The use's sub-action 8 fails −8 where its disabled flags meet the caster's effects (0x007A74DA), after the row
/// (0x007A74B6) and before the reach (0x007A7507, 0x007A750C, 0x007A7518, 0x007A7537, 0x007A7547, 0x007A7553); the
/// creature test is 0x007A747A.
#[test]
fn use_ability_0x007a7440_a_disabled_caster_fails_before_cast_start() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    flags(&mut w, c, paragon_core::FLAG_DISABLE_SPELLS);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    assert_eq!(
        cast_start(&mut f, c, SPELL, c, OBJECT_INVALID, [0.0; 3]),
        Err(paragon_core::DISABLED)
    );
    assert_eq!(
        cast_start(&mut f, c, 999, c, OBJECT_INVALID, [0.0; 3]),
        Err(paragon_core::FAILED)
    );
}

/// `ability_core` as a recorder: object 0 of the event it runs on, kept on OBJECT_SELF as "o0".
struct Core(Arc<Script>);

impl Scripts for Core {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == paragon_core::ABILITY_CORE).then(|| self.0.clone())
    }
}

fn core() -> Core {
    let ops = vec![
        Op::Const(Value::Int(0)),
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Action {
            command: GET_EVENT_OBJECT,
            args: 2,
        },
        Op::Const(Value::String("o0".into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_OBJECT,
            args: 3,
        },
        Op::Retn,
    ];
    Core(Arc::new(Script::assemble(paragon_core::ABILITY_CORE, ops)))
}

/// An active party member's item ability with no cast clip has its CAST_IMPACT run at once, inside the use (the
/// creature's `EventHandler` called at 0x007A77B6, for type 4 at 0x007A7790 and an active member at 0x007A779B), before
/// anything already queued, and the item's place let go after it (0x007A77E5, 0x007A77F1); any other is queued with no
/// delay (0x007A781A). The impact's own tests: CastAnim 0 (0x007A7642) and flag 1 (0x007A76AB) are the host's choice of
/// this path, the item test again at 0x007A77D0.
#[test]
fn use_ability_0x007a7440_a_party_members_item_impact_runs_at_once() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    set_follower_state(&mut w, c, 1);
    let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
    w.get_mut(potion).unwrap().item.as_mut().unwrap().reservations.push(c);
    let mut scripts = core();
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    f.scripts = Some(&mut scripts);
    cast_impact(&mut f, c, ITEM, c, potion, [0.0; 3], &[]);
    assert!(w.next_due().is_none(), "nothing queued: it ran");
    assert_eq!(w.get(c).unwrap().locals.objects.get("o0"), Some(&c));
    assert!(w.get(potion).unwrap().item.as_ref().unwrap().reservations.is_empty());
    // A spell's impact, and an item's outside the party, are queued.
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    f.scripts = Some(&mut scripts);
    cast_impact(&mut f, c, SPELL, c, OBJECT_INVALID, [0.0; 3], &[]);
    assert_eq!(
        w.next_due().map(|q| q.event.kind),
        Some(paragon_core::ABILITY_CAST_IMPACT)
    );
    let other = creature(&mut w, area);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    f.scripts = Some(&mut scripts);
    cast_impact(&mut f, other, ITEM, other, potion, [0.0; 3], &[]);
    assert_eq!(
        w.next_due().map(|q| q.event.kind),
        Some(paragon_core::ABILITY_CAST_IMPACT)
    );
}

/// A save's engine event 24 as `AIMaster::Load` queues it: its place, the creature it places, and the script record's own fields.
fn location_event(at: f64, place: [f32; 3], mover: u32) -> paragon_core::Queued {
    let mut event = paragon_core::EventData::new(1001);
    event.floats = place.to_vec();
    event.objects = vec![mover];
    paragon_core::Queued {
        at,
        event,
        script: None,
    }
}

/// The engine event 24 stays in the world's one event queue where the save had it, with its data, for a save to write back
/// (`CAIEvent::WriteToSave` 0x0079BF10 writes types 10 and 24 with their data), and is taken out in queue order when due.
#[test]
fn ai_event_write_to_save_0x0079bf10_event_24_stays_in_the_queue_with_its_data() {
    let (mut w, area) = world();
    let receiver = creature(&mut w, area);
    let mover = creature(&mut w, area);
    let now = w.now;
    let mut script = paragon_core::EventData::new(1002);
    script.target = receiver;
    w.queue_restored(
        receiver,
        paragon_core::Queued {
            at: now + 5.0,
            event: script,
            script: None,
        },
    );
    w.restore_location_event(receiver, location_event(now + 5.0, [4.0, 5.0, 6.0], mover));
    let pending = w.pending_events();
    assert_eq!(pending.len(), 2, "one queue holds both");
    assert_eq!(pending[0].1.event.plain, None);
    let (to, e) = (pending[1].0, &pending[1].1.event);
    assert_eq!((to, e.plain), (receiver, Some(24)));
    assert_eq!(
        (e.floats.as_slice(), e.objects.as_slice()),
        (&[4.0, 5.0, 6.0][..], &[mover][..])
    );
    // Due: the script event is handed out, the engine event places the creature and is gone.
    w.now += 5.0;
    assert_eq!(w.next_due().map(|q| q.event.kind), Some(1002));
    assert!(w.next_due().is_none());
    assert_eq!(w.get(mover).unwrap().position, [4.0, 5.0, 6.0]);
    assert!(w.pending_events().is_empty());
}

/// A save's engine event 24 (`CCCreature::EventHandler` 0x006A25C0, taken at 0x006A2633) runs no script: it places the
/// creature of its object 0 at its floats 0 to 2 in the receiver's area (the call at 0x006A26AF), that creature and that
/// area both there (0x006A267F, 0x006A2683), the facing kept; its data is freed (0x006A26B3).
#[test]
fn event_handler_0x006a25c0_engine_event_24_places_the_named_creature() {
    let (mut w, area) = world();
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), [0.0; 3]);
    let receiver = creature(&mut w, area);
    let mover = creature(&mut w, elsewhere);
    // Restored from the save with its first entry made, so the move to another area queues no SPAWN (0x006B6C0D).
    w.mark_spawned(mover);
    w.get_mut(mover).unwrap().set_facing(90.0);
    let now = w.now;
    w.restore_location_event(receiver, location_event(now + 1.0, [1.0, 2.0, 3.0], mover));
    assert!(w.next_due().is_none());
    assert_eq!(w.get(mover).unwrap().area, elsewhere, "not due yet");
    w.now += 1.0;
    assert!(w.next_due().is_none(), "no script event");
    let m = w.get(mover).unwrap();
    assert_eq!((m.area, m.position), (area, [1.0, 2.0, 3.0]));
    assert!((m.facing() - 90.0).abs() < 1e-3, "the facing kept");
    // A mover that is not a creature, or a receiver that is not one, places nothing.
    let placeable = w.add(ObjectType::Placeable, "p", "p", elsewhere, [0.0; 3]);
    let now = w.now;
    w.restore_location_event(receiver, location_event(now, [5.0, 5.0, 5.0], placeable));
    w.restore_location_event(placeable, location_event(now, [5.0, 5.0, 5.0], mover));
    assert!(w.next_due().is_none());
    assert_eq!(w.get(placeable).unwrap().area, elsewhere);
    assert_eq!(w.get(mover).unwrap().position, [1.0, 2.0, 3.0]);
}

/// The creature's handler takes event 27 to the net layer and runs nothing (0x006A25D4 not taken, the call at 0x006A25D6),
/// passes 11 to the object's handler unless the creature is the hero (0x006A2604, 0x006A260D), and anything else but 24 too:
/// a save's plain 27 changes nothing, and the hero's destroy is dropped.
#[test]
fn event_handler_0x006a25c0_event_27_changes_nothing_and_the_hero_is_not_destroyed() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let now = w.now;
    assert!(w.restore_plain_event(0x1B, c, c, now));
    assert!(w.next_due().is_none());
    assert!(w.get(c).is_some());
    let hero = w.hero();
    assert!(w.restore_plain_event(0xB, hero, hero, now));
    assert!(w.restore_plain_event(0xB, c, c, now));
    assert!(w.next_due().is_none());
    assert!(w.get(hero).is_some(), "the hero's destroy is dropped");
    assert!(w.get(c).is_none(), "another's is carried out");
    // A type `CAIEvent::ReadFromSave` (0x0079C0C0) has no case for is deleted on load, never queued.
    /// Fixture: an event type outside the switch's plain cases.
    const UNKEPT: i32 = 17;
    let queued = w.queue_len();
    assert!(!w.restore_plain_event(UNKEPT, hero, hero, now));
    assert_eq!(w.queue_len(), queued);
}

/// `AIMaster::Load` (0x0064AAD0) appends each event in file order (`AIEventList::PushBack`, 0x0064ABD9), a file not in time
/// order included; `AddEventLater` (0x0064A740) and `AddEventNow` (0x0064A630) then walk that list as it is, from the back
/// and from the front, not a search of a sorted queue.
#[test]
fn load_0x0064aad0_keeps_the_files_order() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let now = w.now;
    /// Fixture: a later due time than `now`, in seconds.
    const LATER: f64 = 5.0;
    /// Fixture: a plain type `ReadFromSave` keeps (27, one of its switch's cases).
    const KEPT: i32 = 0x1B;
    // The file holds the later event first.
    assert!(w.restore_plain_event(KEPT, c, c, now + LATER));
    assert!(w.restore_plain_event(KEPT, c, c, now));
    let due: Vec<f64> = w.pending_events().iter().map(|(_, q)| q.at).collect();
    assert_eq!(due, [now + LATER, now], "appended as read, not sorted");
}

/// The approach the builder queues (`Commands::UseAbilityStart` 0x00743F50): Range != 0 (0x0074427B) goes within reach of an
/// object (15, 0x00744431 not taken), Range 0 to its melee ring (4, 0x007442E1 not taken), and either at the ground (the
/// target -1, 0x007442E1 and 0x00744431 taken) to a point (14); the turn after it faces the ground point (40) or the object
/// (39) by the same test (0x0074449C).
#[test]
fn use_ability_start_0x00743f50_the_approach_and_the_turn_follow_the_range_and_the_ground() {
    assert_eq!(approach_kind(0, false), SUBACTION_APPROACH_MELEE);
    assert_eq!(approach_kind(2, false), SUBACTION_APPROACH_OBJECT);
    assert_eq!(approach_kind(0, true), SUBACTION_APPROACH_POINT);
    assert_eq!(approach_kind(2, true), SUBACTION_APPROACH_POINT);
    assert_eq!(turn_kind(false), SUBACTION_TURN_OBJECT);
    assert_eq!(turn_kind(true), SUBACTION_TURN_POINT);
}

/// A row whose ConjureAnim, Speed or ConjureVFX cannot be read (0x00744576, 0x00744596, 0x007445B6) queues no sub-action 50
/// in the builder: [`AbilityRow::conjure_unread`] says so, and the row of a fully read ability does not.
#[test]
fn use_ability_start_0x00743f50_a_row_with_an_unreadable_conjure_column_has_no_use() {
    struct Columns(Vec<&'static str>);
    impl Data for Columns {
        fn m2da_int(&self, _: i32, column: &str, _: i32, _: &str) -> Option<i32> {
            (self.0.contains(&column) || ["AbilityType", "TargetType", "Range"].contains(&column)).then_some(0)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }
    let all = ["ConjureAnim", "Speed", "ConjureVFX"];
    assert!(!AbilityRow::read(&Columns(all.to_vec()), 1).unwrap().conjure_unread);
    for missing in 0..3 {
        let some = all
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != missing)
            .map(|(_, c)| *c)
            .collect();
        assert!(
            AbilityRow::read(&Columns(some), 1).unwrap().conjure_unread,
            "column {missing}"
        );
    }
}

/// The conjure's object that is not a creature fails -3 before anything (`CSSubActionHandler::Conjure` 0x007A66A0 at
/// 0x007A66B4, slot 0x10 answering none): a placeable or a gone object, not a disabled caster's -8.
#[test]
fn conjure_0x007a66a0_a_conjure_of_no_creature_fails_minus_3() {
    let (mut w, area) = world();
    let placeable = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    assert_eq!(
        conjure_first_run(&mut w, Some(&Rows), placeable, 2, 40, 0),
        Err(NOT_A_CREATURE)
    );
    let c = creature(&mut w, area);
    w.destroy(c);
    assert_eq!(conjure_first_run(&mut w, Some(&Rows), c, 2, 40, 0), Err(NOT_A_CREATURE));
}

/// A save's engine event 16 (`CCItem::EventHandler` 0x00753B10, `param_1 == 0x10`): one of the item's stack used up, and
/// the last one destroys the item (slots 0x1CC and 0x198); the creature's handler passes 16 on (0x006A2633 taken, 0x006A25C0)
/// and the base handler does nothing with it, so a creature is untouched. Not before it is due.
#[test]
fn event_handler_0x006a25c0_event_16_uses_up_an_items_stack_and_changes_a_creature_not_at_all() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
    w.get_mut(potion).unwrap().item.as_mut().unwrap().stack = 2;
    let now = w.now;
    assert!(w.restore_plain_event(16, potion, potion, now + 1.0));
    assert!(w.restore_plain_event(16, potion, potion, now + 2.0));
    assert!(w.restore_plain_event(16, c, c, now + 1.0));
    assert!(w.next_due().is_none());
    assert_eq!(w.get(potion).unwrap().item.as_ref().unwrap().stack, 2, "not due yet");
    w.now += 1.0;
    assert!(w.next_due().is_none());
    assert_eq!(w.get(potion).unwrap().item.as_ref().unwrap().stack, 1);
    assert!(w.get(c).is_some());
    w.now += 1.0;
    assert!(w.next_due().is_none());
    assert!(w.get(potion).is_none(), "the last one destroys the item");
    assert!(w.get(c).is_some());
}

/// `EVENT_TYPE_ABILITY_ACQUIRED` (script.ldf), what `QueueAbilityAcquiredEvent` (0x0071A450) queues for an item ability.
const ABILITY_ACQUIRED: i32 = 73;

/// The hero and an active follower (both in the pool, so with party data) and an available one (in the pool, not in the
/// active party).
fn item_party() -> (World, u32, u32, u32) {
    let (mut w, area) = world();
    let hero = w.hero();
    let active = creature(&mut w, area);
    let idle = creature(&mut w, area);
    set_follower_state(&mut w, active, 1);
    set_follower_state(&mut w, idle, 2);
    common::events(&mut w);
    (w, hero, active, idle)
}

/// An item of the item ability `ITEM` tagged `tag` put in the hero's backpack, the party's: UnequipItem (393) of an item
/// no one holds (0x006B7690) puts it there, and the party's `OnItemAdded` (0x006313A0) follows.
fn into_pack(w: &mut World, tag: &str) -> u32 {
    let hero = w.hero();
    let i = item(w, OBJECT_INVALID, 1, ITEM, tag, None);
    assert_eq!(
        common::call(w, hero, UNEQUIP_ITEM, &[Value::Object(hero), Value::Object(i)]),
        [Value::Int(1)]
    );
    i
}

/// HasAbility (252) as a script asks it.
fn has_ability(w: &mut World, c: u32, ability: i32) -> bool {
    common::call(w, c, HAS_ABILITY, &[Value::Object(c), Value::Int(ability)]) == [Value::Int(1)]
}

/// The ABILITY_ACQUIRED events due, (to whom, ints).
fn acquired(w: &mut World) -> Vec<(u32, Vec<i32>)> {
    common::events(w)
        .into_iter()
        .filter(|e| e.1 == ABILITY_ACQUIRED)
        .map(|(to, _, _, ints)| (to, ints))
        .collect()
}

/// An item ability entering the party's pack is in each pool member's own ability list, the type-4 vector that
/// `HasAbility` (0x0071BEC0) reads (`AddItemAbilityToMembers` 0x0062FA70 -> `AddAbility` 0x0071EAC0, its add at 0x0071EB52),
/// and each is told once (ABILITY_ACQUIRED, int 0 the 1 of a gain, 0x0071EC97); a second item of the ability with another
/// tag gives no member anything new to be told (the vector holds it: 0x0071EB1C).
#[test]
fn add_ability_0x0071eac0_an_items_ability_is_the_creatures_and_told_once() {
    let (mut w, hero, active, idle) = item_party();
    into_pack(&mut w, "potion_a");
    for c in [hero, active, idle] {
        assert!(has_ability(&mut w, c, ITEM));
    }
    let mut told = acquired(&mut w);
    told.sort();
    let mut want = vec![(hero, vec![1, ITEM]), (active, vec![1, ITEM]), (idle, vec![1, ITEM])];
    want.sort();
    assert_eq!(told, want);
    into_pack(&mut w, "potion_b");
    assert!(acquired(&mut w).is_empty());
    assert!(has_ability_source(&w, hero, ITEM, "potion_b", None));
}

/// The last item of an item ability leaving the pack takes the ability from every member of the active party as a whole
/// (`RemoveItemAbilityFromMembers` 0x0062FB40: no item of the ability left, 0x0062FC5F, so `RemoveAbility` kind 3 at
/// 0x0062FCAC): out of the vector (0x0071EFD5) and told (ABILITY_ACQUIRED with -1, 0x0071EF73). A pool member outside the
/// active party is not asked (the loop is over the active list, +0x234) and keeps it.
#[test]
fn remove_item_ability_from_members_0x0062fb40_the_last_item_takes_it_from_the_active_party() {
    let (mut w, hero, active, idle) = item_party();
    let potion = into_pack(&mut w, "potion_a");
    acquired(&mut w);
    w.destroy(potion);
    assert!(!has_ability(&mut w, hero, ITEM));
    assert!(!has_ability(&mut w, active, ITEM));
    assert!(has_ability(&mut w, idle, ITEM), "not in the active party");
    let mut told = acquired(&mut w);
    told.sort();
    let mut want = vec![(hero, vec![-1, ITEM]), (active, vec![-1, ITEM])];
    want.sort();
    assert_eq!(told, want);
    // Given again, it is new to the active members only.
    into_pack(&mut w, "potion_a");
    let mut told = acquired(&mut w);
    told.sort();
    let mut want = vec![(hero, vec![1, ITEM]), (active, vec![1, ITEM])];
    want.sort();
    assert_eq!(told, want);
}

/// An item leaving while an item of the ability with another tag is still held lets go of its own source only
/// (`FindAbilityItem` 0x006A6400's fallback found at 0x0062FC5F, so `RemoveAbility` kind 2, which skips the vector's erase
/// at 0x0071EF66): the creature keeps the ability, is told nothing, and the item's tag is no source any more.
#[test]
fn remove_item_ability_from_members_0x0062fb40_another_tag_keeps_the_ability() {
    let (mut w, hero, ..) = item_party();
    let a = into_pack(&mut w, "potion_a");
    into_pack(&mut w, "potion_b");
    acquired(&mut w);
    w.destroy(a);
    assert!(has_ability(&mut w, hero, ITEM));
    assert!(acquired(&mut w).is_empty());
    assert!(!has_ability_source(&w, hero, ITEM, "potion_a", None));
    assert!(has_ability_source(&w, hero, ITEM, "potion_b", None));
}

/// A creature joining the pool takes the hero's item abilities through `AddAbility` (`AddInstancesToStats` 0x0062A8A0, each
/// instance with a source item): they are its own and it is told of each.
#[test]
fn add_instances_to_stats_0x0062a8a0_a_joiner_has_and_is_told_the_heros_item_abilities() {
    let (mut w, area) = world();
    into_pack(&mut w, "potion_a");
    common::events(&mut w);
    let late = creature(&mut w, area);
    assert!(!has_ability(&mut w, late, ITEM));
    set_follower_state(&mut w, late, 2);
    assert!(has_ability(&mut w, late, ITEM));
    assert!(has_ability_source(&w, late, ITEM, "potion_a", None));
    assert_eq!(acquired(&mut w), [(late, vec![1, ITEM])]);
}

/// `ForScript_GetRemainingCooldown` (0x0071CE60, used by CanUseAbility at 0x0071D126): `CooldownManager::Find` matches the ability
/// id and the tag (0x0071CE78) for every ability type, so a cooldown kept under another tag is another entry and does not
/// refuse an ability asked under the empty tag.
#[test]
fn get_remaining_cooldown_0x0071ce60_finds_the_exact_ability_and_tag_for_a_non_item_ability() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    w.now = 1.0;
    w.get_mut(c)
        .unwrap()
        .creature
        .cooldowns
        .insert((MELEE_SHIELD, "other".into()), 5.0);
    item(&mut w, c, 3, -1, "shield", Some(1));
    item(&mut w, c, 5, -1, "staff", Some(0));
    let under_other_tag = reason(can_use(&mut w, c, MELEE_SHIELD, ""));
    assert!(
        !matches!(under_other_tag, Err(None)),
        "no cooldown under the empty tag: the refusal, if any, is the conditions' ({under_other_tag:?})"
    );
    w.get_mut(c)
        .unwrap()
        .creature
        .cooldowns
        .insert((MELEE_SHIELD, String::new()), 5.0);
    assert!(can_use(&mut w, c, MELEE_SHIELD, "").is_err(), "the exact entry refuses");
}

/// A party's saved pack is read by `ItemLocation::LoadItemList` (0x007626C0, from `Inventory::Load` 0x00740790 after every
/// pool member, `CCParty::Load` 0x00637D50): each item is added in the list's order through the location's `Add`
/// (the `CALL EDX` at 0x007628F8 of the loader, `Add` 0x00762240's success tail 0x00762558 reaching the party's `OnItemAdded`
/// 0x006313A0), so the pool is given the item abilities as an item arriving gives them. The creatures are not loading
/// (creature +0xC58 is set only inside `CCCreature::Load` 0x006ABDC0, 0x006ABE40), so each is told of the ability, once
/// (0x0071EC77). The first item of an ability and tag is the source; a later one of the tag is not (0x0062FACB).
#[test]
fn item_location_load_item_list_0x007626c0_a_saved_pack_gives_the_pool_its_item_abilities() {
    let (mut w, hero, active, idle) = item_party();
    let party = w.party();
    let saved = |tag: &str| SavedItem {
        resref: "gen_im_potion".into(),
        tag: tag.into(),
        stack: 1,
        ability: ITEM,
        ..SavedItem::default()
    };
    let mut ids = Vec::new();
    {
        let mut f = Functions::new(&mut w);
        for tag in ["potion_a", "potion_a", "potion_b"] {
            ids.push(restore_item(&mut f, party, &saved(tag), Holding::Pack).unwrap());
        }
    }
    for c in [hero, active, idle] {
        assert!(has_ability(&mut w, c, ITEM));
        assert!(has_ability_source(&w, c, ITEM, "potion_a", Some(ids[0])));
        assert!(!has_ability_source(&w, c, ITEM, "potion_a", Some(ids[1])));
        assert!(has_ability_source(&w, c, ITEM, "potion_b", Some(ids[2])));
    }
    let mut told = acquired(&mut w);
    told.sort();
    let mut want = vec![(hero, vec![1, ITEM]), (active, vec![1, ITEM]), (idle, vec![1, ITEM])];
    want.sort();
    assert_eq!(told, want);
}

/// A creature leaving the active party keeps its item abilities: `CCParty::Remove` (0x006377E0) calls
/// `GuiAbilitiesRemoveIfOwner` (0x00719B50, the call at 0x006378EB) on the first active member's stats with the creature that
/// left, and that acts only for the stats of that very creature, which the removal (0x00637828) has just taken out of the list.
/// Nothing is taken and nobody is told.
#[test]
fn remove_0x006377e0_a_creature_leaving_the_active_party_keeps_its_item_abilities() {
    let (mut w, _, active, _) = item_party();
    into_pack(&mut w, "potion_a");
    acquired(&mut w);
    set_follower_state(&mut w, active, 2);
    assert!(has_ability(&mut w, active, ITEM));
    assert!(has_ability_source(&w, active, ITEM, "potion_a", None));
    assert!(acquired(&mut w).is_empty());
}

/// A creature leaving the pool loses its party data (`RemoveFromPartyPool` 0x0063B8B0 calls `UnregisterAttributes`
/// 0x00719B70 at 0x0063B962, which deletes it), its quick bars with it, and keeps its own abilities (nothing removes a
/// type-4 ability). Joining again gives it new party data and the hero's item abilities (`AddToPool` 0x0063A020).
#[test]
fn remove_from_party_pool_0x0063b8b0_a_creature_leaving_the_pool_loses_its_party_data() {
    let (mut w, _, active, _) = item_party();
    let potion = into_pack(&mut w, "potion_a");
    w.interface.quickbars.entry(active).or_default();
    acquired(&mut w);
    set_follower_state(&mut w, active, 0);
    assert!(!w.interface.quickbars.contains_key(&active));
    assert!(has_ability(&mut w, active, ITEM));
    assert!(acquired(&mut w).is_empty());
    set_follower_state(&mut w, active, 1);
    assert!(has_ability_source(&w, active, ITEM, "potion_a", Some(potion)));
}

/// `CCCreature::RaiseProjectileLaunched` (0x006AFA40): the look-at's loaded byte is cleared (0x006AFA6F) and the oldest loaded
/// projectile popped by `CCObject::RaiseProjectileLaunched` whatever the record's ability; an ability of 0 raises no event
/// (the gate at 0x006AFAAA), so a weapon shot's launch queues nothing for the script.
#[test]
fn raise_projectile_launched_0x006afa40_pops_the_queue_and_raises_no_event_for_no_ability() {
    let (mut w, area) = world();
    let caster = creature(&mut w, area);
    w.get_mut(caster)
        .unwrap()
        .creature
        .loaded
        .on_anim_event_projectile_load(70);
    w.get_mut(caster)
        .unwrap()
        .creature
        .loaded
        .on_anim_event_projectile_load(71);
    let queued = w.queue_len();
    let popped = paragon_core::projectile_launched(&mut Functions::new(&mut w), caster, 0, OBJECT_INVALID, [0.0; 3]);
    assert_eq!(popped, Some(70));
    assert_eq!(w.queue_len(), queued, "no event for ability 0");
    assert!(!w.get(caster).unwrap().creature.loaded.look_loaded);
    assert_eq!(w.get(caster).unwrap().creature.loaded.queue, [71]);
}

/// The use's sub-action 8 (0x007A7440): the item is object 1 of the cast's events only for an item ability (`AbilityType` 4,
/// 0x007A757B); a spell used with an item set leaves it invalid.
#[test]
fn use_ability_0x007a7440_object_1_is_the_item_only_for_an_item_ability() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let potion = item(&mut w, c, 1, ITEM, "gen_im_potion", None);
    let mut scripts = core();
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    f.scripts = Some(&mut scripts);
    cast_impact(&mut f, c, SPELL, c, potion, [0.0; 3], &[]);
    let queued = w.next_due().expect("queued");
    assert_eq!(queued.event.objects[1], OBJECT_INVALID);
}

/// 0x007A747A: a use by an object that is not a creature fails -3 (`COMMAND_FAILED_INVALID_DATA`); the exe asks no health of
/// the creature, so a dead one goes on.
#[test]
fn use_ability_0x007a7440_a_non_creature_fails_invalid_data_and_a_dead_creature_goes_on() {
    let (mut w, area) = world();
    let door = w.add(ObjectType::Placeable, "p", "p", area, [0.0; 3]);
    let c = creature(&mut w, area);
    common::set_health(&mut w, c, 0.0);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    assert_eq!(
        cast_start(&mut f, door, SPELL, c, OBJECT_INVALID, [0.0; 3]),
        Err(paragon_core::INVALID_DATA)
    );
    assert_eq!(cast_start(&mut f, c, SPELL, c, OBJECT_INVALID, [0.0; 3]), Ok(()));
}

/// `EffectMatcher::VfxIs` (0x00742D10): `CDataArrays::GetInteger(2)` on the effect's engine arguments (0x00742D19), compared with
/// the row (0x00742D20). A use's end takes off the conjure effect whose engine int 2 is the row, whatever its script int 0 holds.
#[test]
fn effect_matcher_vfx_is_0x00742d10_compares_the_engine_int_2_not_the_script_int_0() {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    let id = add_conjure_effect(&mut f, c, 12, SPELL, 1500);
    for e in w.get_mut(c).unwrap().effects.iter_mut().filter(|e| e.id == id) {
        assert_eq!(
            e.engine.ints.get(2),
            Some(&12),
            "the native visual's start wrote the row there"
        );
        e.ints[0] = 99;
    }
    let listed = |w: &World| w.get(c).unwrap().effects.iter().any(|e| e.id == id);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    remove_visual_effects(&mut f, c, 99, SPELL);
    assert!(listed(&w), "the script int 0 is not what is compared");
    let mut f = Functions::new(&mut w);
    f.data = Some(&Rows);
    remove_visual_effects(&mut f, c, 12, SPELL);
    assert!(!listed(&w), "the engine int 2 is");
}

/// `CCCreatureStats::SetAbilityGuiAttribute` (0x00719A40) over `CreatureAbilities::FindInstance` (0x0062AF90): the ability's Status
/// is written only where the stats have their `CreatureAbilities` and an instance is found in the list of the ability's type: the
/// creature's own abilities for a spell or mode, its item-ability instances (`GetInstanceList(4)`, 0x00629F90) for an item's.
#[test]
fn set_ability_gui_attribute_writes_only_for_an_instance_of_a_creature_with_party_data() {
    use paragon_core::{ItemInstance, find_instance};
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    let o = w.get_mut(c).unwrap();
    o.abilities.add_ability(MODE);
    o.creature.modal.push(MODE);
    let data: Option<&dyn Data> = Some(&Rows);
    assert!(find_instance(&w, data, c, MODE));
    assert!(!find_instance(&w, data, c, SPELL), "a spell the creature does not have");
    assert!(!find_instance(&w, data, c, 99), "no AbilityType");
    let o = w.get_mut(c).unwrap();
    assert!(
        !o.set_ability_gui_attribute(false, true, MODE, 0),
        "no CreatureAbilities"
    );
    assert!(
        !o.set_ability_gui_attribute(true, false, SPELL, 0),
        "no instance of the ability"
    );
    assert_eq!(
        o.creature.ability_status(MODE),
        1,
        "nothing written: the mode's own Status"
    );
    assert!(o.set_ability_gui_attribute(true, true, MODE, 0));
    assert_eq!(o.creature.ability_status(MODE), 0);
    // An item's ability is found in the item instances, not in the creature's abilities.
    assert!(!find_instance(&w, data, c, ITEM));
    w.party_state.item_abilities.insert(
        c,
        vec![ItemInstance {
            ability: ITEM,
            tag: "ring".into(),
            item: 5,
        }],
    );
    assert!(find_instance(&w, data, c, ITEM));
    let o = w.get_mut(c).unwrap();
    assert!(o.set_ability_gui_attribute(true, true, ITEM, 1));
    assert_eq!(o.creature.ability_status(ITEM), 1);
}

/// `CCCreatureStats::RemoveAbility` 0x0071EF00 (script command 254, 0x00669BA2): the party's tracking is worked out again
/// only for a held ability, and only for a creature in the party (`IsInParty`, tested at 0x0071EFF6): one outside it, or one
/// that does not hold the ability, leaves the stored tracking as it is.
#[test]
fn remove_ability_0x0071eff6_works_out_the_tracking_only_for_a_held_ability_of_a_party_member() {
    const SURVIVAL_RANK_ONE: i32 = 100_051;
    let (mut w, area) = world();
    let member = common::creature(&mut w, area, 0, [0.0; 3]);
    let outsider = common::creature(&mut w, area, 0, [1.0, 0.0, 0.0]);
    set_follower_state(&mut w, member, 1);
    for c in [member, outsider] {
        w.get_mut(c).unwrap().abilities.add_ability(SURVIVAL_RANK_ONE);
    }
    let stale = |w: &mut World| w.survival.rank = 3;
    let remove = |w: &mut World, c: u32, ability: i32| {
        common::call(w, c, REMOVE_ABILITY, &[Value::Object(c), Value::Int(ability)]);
    };
    stale(&mut w);
    remove(&mut w, outsider, SURVIVAL_RANK_ONE);
    assert_eq!(w.survival.rank, 3, "outside the party: not worked out");
    stale(&mut w);
    remove(&mut w, member, SURVIVAL_RANK_ONE + 1);
    assert_eq!(w.survival.rank, 3, "not held: not worked out");
    remove(&mut w, member, SURVIVAL_RANK_ONE);
    assert_eq!(w.survival.rank, 0, "a held ability of a member: worked out again");
}
