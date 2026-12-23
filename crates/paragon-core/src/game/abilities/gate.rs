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
use crate::game::commands::queue::Orders;
use crate::game::commands::{SUBACTION_ANIMATION, SUBACTION_CONJURE, USE_ABILITY};
use crate::game::effects::queries;
use crate::game::items;
use crate::game::items::can_use;
use crate::game::party::item_abilities;
use crate::gui::quickbar;
use crate::scripting::value::OBJECT_INVALID;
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
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub status: i32,
    pub reason: Option<i32>,
    pub why: String,
}

/// The double at 0x00AE7FF0 the fatigue's modifier is multiplied by (`FMUL qword` at 0x0071D055): the float 0.01,
/// widened.
const FATIGUE_PER_CENT: f32 = 0.01;

/// The cost the gate compares with mana or stamina: abi_base's `Cost` × (1 + fatigue's modifier / 100), whole, with no
/// difficulty term (0x0071D032..0x0071D06D; the scripts' own `Ability_GetAbilityCost` rounds and is the scripts'). The
/// product at 0x0071D055 and the following sum both round to 24 bits (0x00865D67).
pub(crate) fn engine_cost(cost: f32, fatigue: f32) -> f32 {
    let factor = fatigue * FATIGUE_PER_CENT + 1.0;
    factor * cost
}

/// The exact cost and available resource on a failed cost check. Turning off a mode is free.
pub(crate) fn unpaid_cost(
    tables: &dyn Data,
    properties: &crate::world::properties::set::CreatureProperties,
    modal: &[i32],
    ability: i32,
) -> Option<(f32, f32)> {
    let mana = properties.value(crate::game::combat::MANA_STAMINA, CURRENT);
    let cost = engine_cost(abi_base::cost(tables, ability), properties.value(FATIGUE, MODIFIER));
    (cost > mana && !modal.contains(&BLOOD_MAGIC) && !modal.contains(&ability)).then_some((cost, mana))
}

impl Orders {
    /// CanUseAbility (0x0071D12F..0x0071D16C) reads the ability from the current command.
    /// The front step counts even before its first tick or while its handler is running.
    pub(crate) fn conjuring(&self) -> Option<i32> {
        let command = self.current.as_ref()?;
        (command.kind == USE_ABILITY
            && matches!(
                self.sub_actions.front_type(),
                Some(SUBACTION_CONJURE | SUBACTION_ANIMATION)
            ))
        .then(|| command.int(0))
    }
}

/// `CCCreatureStats::CanUseAbility(ability, reason, tag)` (0x0071CE90): the module's head, in its order. `tag` is the
/// item's tag for an item ability. An empty tag allows any stack. None means the interface lost
/// the bound item. Ok is the line a pass leaves written (the conditions' stray one, or none).
pub(crate) fn can_use_ability(
    game: &mut Game<'_>,
    caster: u32,
    ability: i32,
    tag: Option<&str>,
) -> Result<Option<i32>, Refusal> {
    let no = |status: i32, reason: Option<i32>, why: String| Refusal { status, reason, why };
    if ability == 0 {
        return Err(no(FAILED, None, "no ability".into()));
    }
    if game.world.get(caster).is_none() {
        return Err(no(FAILED, None, "the caster is gone".into()));
    }
    let tables = game.tables;
    // `ScriptBackend::GetAbilityType` 0x00719990, called by CanUseAbility: 0 where absent (0x007199BC).
    let ability_type = abi_base::ability_type(tables, ability).unwrap_or(0);
    if ability_type == ITEM_TYPE {
        let has_party_data = quickbar::has_party_data(game.world, caster);
        let item = if has_party_data {
            tag.and_then(|tag| item_abilities::instance_of(game.world, caster, ability, tag))
                .map(|i| i.item)
                .filter(|&item| item != OBJECT_INVALID)
        } else {
            None
        };
        if let Some(item) = item {
            if !can_use::can_use_item(game, caster, item) {
                return Err(no(FAILED, Some(0), "the caster may not use the ability's item".into()));
            }
        } else if has_party_data || !game.world.abilities(caster).is_some_and(|o| o.holds(ability)) {
            return Err(no(
                FAILED,
                Some(REASON_NO_ITEM),
                "the caster has no source of that item ability (and tag)".into(),
            ));
        }
    }
    let world = &*game.world;
    let (Some(properties), Some(abilities)) = (world.properties(caster), world.abilities(caster)) else {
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
    if queries::effects_flags(world, tables, caster) & mask != 0 {
        return Err(no(
            crate::game::combat::ability::DISABLED,
            Some(REASON_DISABLED),
            "an effect on the caster disables abilities of this type".into(),
        ));
    }
    if let Some((cost, mana)) = unpaid_cost(tables, properties, &c.modal, ability) {
        let uses_mana = uses_mana(tables, properties.value(CURRENT_CLASS, BASE) as i32);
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
    let cooldown_tag = if ability_type == ITEM_TYPE {
        tag.unwrap_or_default()
    } else {
        ""
    };
    let left = abilities.cooldowns().remaining(ability, cooldown_tag);
    if left > 0.0 {
        return Err(no(FAILED, written, format!("on cooldown, {left:.1} s left")));
    }
    if world.orders(caster).and_then(Orders::conjuring) == Some(ability) {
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
            for (bit, ok, reason) in [
                (0x1, melee(main) || melee(off) || main == 0, REASON_MELEE),
                (0x2, off == 3, REASON_SHIELD),
                (0x40, melee(off) && main == off, REASON_DUAL), // 0x0071C44A, 0x0071C44E
            ] {
                if mask & bit != 0 {
                    passed = ok;
                    if !passed {
                        written = Some(reason);
                    }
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

#[cfg(test)]
mod cost_tests {
    /// At fatigue 19 the single-precision cost slightly exceeds a balance of 47.6.
    #[test]
    fn the_gate_rounds_the_fatigue_product_before_adding_one() {
        assert_eq!(super::engine_cost(40.0, 19.0), 47.600_002_f32);
    }
}
