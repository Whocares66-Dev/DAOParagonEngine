//! Whether a creature may use an ability now.
//!
//! One rule answers it for everyone who asks (`CCCreatureStats::CanUseAbility` 0x0071CE90): the use's command when it
//! starts (`Commands::UseAbilityStart` 0x00743F50: on a refusal no step is built), the player's order and the aim
//! (`GameModeExplore` 0x00711B50, 0x00711E80), and the quickbar greying its slots (0x0071D1B0). The tests, in order,
//! the first that fails refusing:
//! 1. ability 0 is refused;
//! 2. an item ability needs an item it comes from, and the creature must be able to use that item;
//! 3. a mode the creature has on is usable at once, whatever follows, so a sustained ability can always be turned off;
//! 4. an effect may disable abilities of the type, or all input;
//! 5. the cost, against mana or stamina (Blood Magic on excuses it);
//! 6. the ability's use conditions: its weapons, the appearance, the class, a mode it needs ([`use_conditions`]);
//! 7. the cooldown: time left refuses, writing no reason;
//! 8. the same ability's own conjure under way.
//!
//! A refusal carries the talk-table line the interface shows. The gate only compares the cost: the ability's script
//! takes it.

use crate::game::Game;
use crate::game::combat::ability::{ITEM_TYPE, disabled_mask};
use crate::game::combat::attack::FAILED;
use crate::game::effects::queries;
use crate::game::items;
use crate::game::items::can_use;
use crate::game::party::item_abilities;
use crate::gui::quickbar;
use crate::tables::{abi_base, apr_base, cla_data};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::{BASE, CURRENT, MODIFIER};

/// The talk-table lines a refusal shows (DAOLib dev/ABILITIES.md, "Why an ability is greyed"): an item ability whose
/// item is gone; an effect disabling the type; the cost, of mana or of stamina; the ability already being cast.
pub const REASON_NO_ITEM: i32 = 244_342;
pub(crate) const REASON_DISABLED: i32 = 223_888;
pub(crate) const REASON_NO_MANA: i32 = 376_267;
pub(crate) const REASON_NO_STAMINA: i32 = 376_268;
pub(crate) const REASON_CASTING: i32 = 395_779;

/// The use conditions' lines (`ForScript_CanUseConditionedAbility` 0x0071C310: 0x364D9 ranged, 0x364DA melee, 0x364DB
/// shield, 0x4D082 dual weapons, 0x5C674 two-handed, 0x5D8BE appearance group, 0x4BE85 mode).
pub(crate) const REASON_RANGED: i32 = 222_425;
pub(crate) const REASON_MELEE: i32 = 222_426;
pub(crate) const REASON_SHIELD: i32 = 222_427;
pub(crate) const REASON_DUAL: i32 = 315_522;
pub(crate) const REASON_TWO_HANDED: i32 = 378_484;
pub(crate) const REASON_APPEARANCE_GROUP: i32 = 383_166;
pub(crate) const REASON_MODE: i32 = 311_941;

/// Blood Magic, the mode whose being on excuses the cost (0x29CC tested at 0x0071D0CF).
pub(crate) const BLOOD_MAGIC: i32 = 10_700;

/// properties.gda's fatigue (41), whose modifier raises the cost.
pub(crate) const FATIGUE: i32 = 41;
/// The property `CCCreatureStats::GetClass` (0x0071B010) reads, `push 0x1b` at 0x0071B036.
pub const CURRENT_CLASS: i32 = 27;

/// A refusal: the use command's status (−1, or −8 for a disabling effect), the talk-table line the exe leaves written
/// (none where nothing was written: a cooldown, a missing caster; an item the creature may not use writes 0), and the
/// refusal in words for the remote control.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub status: i32,
    pub reason: Option<i32>,
    pub why: String,
}

/// The double at 0x00AE7FF0 the fatigue's modifier is multiplied by (`FMUL qword` at 0x0071D055): the float 0.01,
/// widened.
const FATIGUE_PER_CENT: f64 = 0.009_999_999_776_482_582;

/// The cost the gate compares with mana or stamina: abi_base's `Cost` × (1 + fatigue's modifier / 100), whole, with no
/// difficulty term (0x0071D032..0x0071D06D; the scripts' own `Ability_GetAbilityCost` rounds and is the scripts'). The
/// factor is made on the x87 stack in double (`FMUL qword [0x00AE7FF0]`, `FADD qword` 1.0) and rounded to a float once
/// (`FSTP float` at 0x0071D061), then times the cost and rounded again (0x0071D069..0x0071D06D).
fn engine_cost(cost: f32, fatigue: f32) -> f32 {
    let factor = (f64::from(fatigue) * FATIGUE_PER_CENT + 1.0) as f32;
    factor * cost
}

/// `CreatureAbilities::CanUseItem` (0x0062AA80): the instance of the ability and `tag`, its source item an item that
/// exists, and the creature's use test of that item (`ForScript_CanUseItem` 0x006AE8B0).
fn can_use_item(game: &mut Game<'_>, creature: u32, ability: i32, tag: &str) -> bool {
    let Some(item) = item_abilities::instance_of(game.world, creature, ability, tag).map(|i| i.item) else {
        return false;
    };
    if game.world.item(item).is_none() {
        return false;
    }
    can_use::can_use_item(game, creature, item)
}

/// `CCCreatureStats::CanUseAbility(ability, reason, tag)` (0x0071CE90): the module's head, in its order. `tag` is the
/// item's tag for an item ability. Ok is the line a pass leaves written (the conditions' stray one, or none).
pub fn can_use_ability(game: &mut Game<'_>, caster: u32, ability: i32, tag: &str) -> Result<Option<i32>, Refusal> {
    let no = |status: i32, reason: Option<i32>, why: String| Refusal { status, reason, why };
    if ability == 0 {
        return Err(no(FAILED, None, "no ability".into()));
    }
    if game.world.get(caster).is_none() {
        return Err(no(FAILED, None, "the caster is gone".into()));
    }
    let tables = game.tables();
    // `ScriptBackend::GetAbilityType` 0x00719990, called by CanUseAbility: 0 where absent (0x007199BC).
    let ability_type = abi_base::ability_type(tables, ability).unwrap_or(0);
    if ability_type == ITEM_TYPE {
        if !item_abilities::has_ability_source(game.world, caster, ability, tag, None) {
            return Err(no(
                FAILED,
                Some(REASON_NO_ITEM),
                "the caster has no source of that item ability (and tag)".into(),
            ));
        }
        if quickbar::has_party_data(game.world, caster) && !can_use_item(game, caster, ability, tag) {
            return Err(no(FAILED, Some(0), "the caster may not use the ability's item".into()));
        }
    }
    let world = &*game.world;
    let (Some(_), Some(properties), Some(abilities)) =
        (world.get(caster), world.properties(caster), world.abilities(caster))
    else {
        return Err(no(FAILED, None, "the caster is gone".into()));
    };
    // The stats asked are a creature's (`CCCreatureStats`): its callers have the creature's.
    let Some(c) = world.creature(caster) else {
        return Err(no(FAILED, None, "the caster is not a creature".into()));
    };
    if c.modal.contains(&ability) {
        return Ok(None); // 0x0071CF95
    }
    let mask = disabled_mask(ability_type) | crate::game::effects::FLAG_DISABLE_INPUT;
    if queries::effects_flags(world, Some(tables), caster) & mask != 0 {
        return Err(no(
            crate::game::combat::ability::DISABLED,
            Some(REASON_DISABLED),
            "an effect on the caster disables abilities of this type".into(),
        ));
    }
    let property = |p: i32, kind: crate::world::properties::PropertyValue| properties.value(p, kind);
    let mana = property(crate::game::combat::MANA_STAMINA, CURRENT);
    let cost = engine_cost(abi_base::cost(tables, ability), property(FATIGUE, MODIFIER));
    if cost > mana && !c.modal.contains(&BLOOD_MAGIC) {
        let uses_mana = uses_mana(tables, property(CURRENT_CLASS, BASE) as i32);
        return Err(no(
            FAILED,
            Some(if uses_mana { REASON_NO_MANA } else { REASON_NO_STAMINA }),
            format!("costs {cost} and the caster has {mana}"),
        ));
    }
    let (passed, written) = use_conditions(world, tables, caster, ability, -1);
    if !passed {
        return Err(no(
            FAILED,
            written,
            format!("the ability's conditions are not met (reason {written:?})"),
        ));
    }
    // The timer looked under is the function's own tag, which takes the asked tag only for an item ability
    // (0x0071CF08).
    let cooldown_tag = if ability_type == ITEM_TYPE { tag } else { "" };
    let left = abilities.cooldowns().remaining(ability, cooldown_tag);
    if left > 0.0 {
        return Err(no(FAILED, written, format!("on cooldown, {left:.1} s left")));
    }
    // The creature's current command is a use of this ability in its conjure (0x0071D12F..0x0071D162).
    if world
        .orders(caster)
        .is_some_and(|q| q.sub_actions.conjuring() == Some(ability))
    {
        return Err(no(FAILED, Some(REASON_CASTING), "the ability is being cast".into()));
    }
    Ok(written)
}

/// Whether a creature of `class` has mana rather than stamina: the stats' flag (+0x6C), set from `cla_data`'s
/// `BUsesMana` at the class's row each time the class is set (0x0071A070).
pub fn uses_mana(tables: &dyn Data, class: i32) -> bool {
    cla_data::b_uses_mana(tables, class) != 0
}

/// An ability's use conditions (`ScriptBackend::ForScript_CanUseConditionedAbility` 0x0071C310): those of abi_base's
/// `Conditions` also in `asked` (the gate asks every bit; the scripts' CanUseConditionedAbility its mask). Answers
/// whether they pass and the line left written: a failure's own, and on a pass the line of a weapon test that failed
/// before a later one passed (each failure is written at once, 0x0071C41B, 0x0071C43A, 0x0071C458, and nothing clears
/// it), which the gate keeps when its cooldown refuses.
///
/// In order:
/// - the weapons (melee 0x1, shield 0x2, ranged 0x4, dual 0x40, two-handed 0x80), by the main and off hands' bitm_base
///   `Type` (2 melee, 3 shield, 6 ranged): ranged decides alone; otherwise each of melee, shield and dual sets one flag
///   in turn, so the last tested decides; two-handed needs a two-handed melee main hand, refusing at once, and passes
///   the weapons whatever the flag;
/// - the appearance group (0x100): `Condition_AppGroup` and the appearance's restriction group must share a bit;
/// - the class (0x800 warrior, 0x200 mage, 0x400 rogue), when any is asked: the creature's class bit, any other class
///   passing;
/// - the mode (0x10): `Condition_Mode`, when not 0, must be on.
pub(crate) fn use_conditions(
    world: &World,
    tables: &dyn Data,
    o: u32,
    ability: i32,
    asked: i32,
) -> (bool, Option<i32>) {
    let mask = abi_base::conditions(tables, ability) & asked;
    let mut written = None;
    if mask == 0 {
        return (true, written);
    }
    if mask & 0xC7 != 0 {
        let (main, off, two_handed) = items::hand_types(world, tables, o);
        let melee = |t: i32| t == 2;
        if mask & 0x4 != 0 {
            if main != 6 {
                return (false, Some(REASON_RANGED)); // 0x0071C3E0
            }
        } else {
            let mut passed = true;
            if mask & 0x1 != 0 {
                passed = melee(main) || melee(off) || main == 0;
                if !passed {
                    written = Some(REASON_MELEE);
                }
            }
            if mask & 0x2 != 0 {
                passed = off == 3;
                if !passed {
                    written = Some(REASON_SHIELD);
                }
            }
            if mask & 0x40 != 0 {
                passed = melee(off) && main == off; // 0x0071C44A, 0x0071C44E
                if !passed {
                    written = Some(REASON_DUAL);
                }
            }
            if mask & 0x80 != 0 {
                if !(melee(main) && two_handed) {
                    return (false, Some(REASON_TWO_HANDED));
                }
                passed = true; // 0x0071C47A
            }
            if !passed {
                return (false, written); // 0x0071C4A4
            }
        }
    }
    if mask & 0x100 != 0 {
        let group = world
            .model_state(o)
            .map_or(0, |c| apr_base::appearance_restriction_group(tables, c.appearance));
        if abi_base::condition_app_group(tables, ability) & group == 0 {
            return (false, Some(REASON_APPEARANCE_GROUP));
        }
    }
    if mask & 0xE00 != 0 {
        let class = world.properties(o).map_or(0.0, |c| c.value(CURRENT_CLASS, BASE)) as i32;
        if let Some(reason) = class_refusal(class, mask) {
            return (false, Some(reason));
        }
    }
    if mask & 0x10 != 0 {
        let mode = abi_base::condition_mode(tables, ability);
        if mode != 0 && !world.creature(o).is_some_and(|c| c.modal.contains(&mode)) {
            return (false, Some(REASON_MODE));
        }
    }
    (true, written)
}

/// The class condition's refusal (0x0071C536..0x0071C5A0): a warrior (1) without 0x800 is refused 383167, a mage (2)
/// without 0x200 383168, a rogue (3) without 0x400 383169; another class never.
fn class_refusal(class: i32, mask: i32) -> Option<i32> {
    match class {
        1 if mask & 0x800 == 0 => Some(383_167),
        2 if mask & 0x200 == 0 => Some(383_168),
        3 if mask & 0x400 == 0 => Some(383_169),
        _ => None,
    }
}

/// A test's creature whose current command is a use of `ability` in its conjure, as the gate's last test reads it.
#[cfg(test)]
pub(crate) fn conjuring_for_test(world: &mut World, creature: u32, ability: i32) {
    use crate::game::cast::use_ability::{CastPhase, Casting, UseAbility};
    let casting = Casting {
        command: 1,
        ability,
        target: crate::scripting::value::OBJECT_INVALID,
        point: crate::math::Vec3::ZERO,
        seen: crate::math::Vec3::ZERO,
        vector: crate::math::Vec3::ZERO,
        item: crate::scripting::value::OBJECT_INVALID,
        row: crate::game::combat::ability::AbilityRow::default(),
        reach: None,
        melee: false,
        loop_anim: None,
        flight: None,
        stance: None,
        moves: crate::game::combat::ability::UseMoves {
            approach: false,
            turn: false,
        },
        conjure: 1.0,
        conjure_effect: 0,
        conjure_speed: 1.0,
        walked_off: false,
        turning: false,
        approach_begun: false,
        turn_begun: false,
        aim_fire: false,
        approach: crate::game::approach::Approach::default(),
        phase: CastPhase::Conjure {
            from: 0.0,
            until: 1.0,
            loop_from: None,
        },
        load: None,
        loaded: None,
        shot: None,
        away: 0.0,
    };
    if let Some(o) = world.orders_mut(creature) {
        o.sub_actions = crate::game::carry_out::SubActionList::of(UseAbility::queued_by_pending(casting).to_vec());
    }
}

#[cfg(test)]
mod cost_tests {
    /// When a caster with fatigue 19 and 47.6 mana or stamina asks for an ability whose table cost is 40, the gate
    /// shall let the cost be paid: the factor is made in double from the fatigue and the float 0.01 and rounded to a
    /// float once, which gives 47.599998 and not single precision's 47.600002. [CCCreatureStats::CanUseAbility
    /// 0x0071CE90: FMUL qword [0x00AE7FF0], FADD qword 1.0, FSTP float at 0x0071D055..0x0071D061, then FMUL float, FSTP
    /// float]
    #[test]
    fn a_caster_pays_a_cost_whose_fatigue_factor_is_made_in_double() {
        let held = 47.6_f32;
        assert!(super::engine_cost(40.0, 19.0) <= held);
    }
}
