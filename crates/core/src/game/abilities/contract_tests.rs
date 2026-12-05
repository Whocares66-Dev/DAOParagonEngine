//! The abilities' requirements (what a creature holds of its abilities between uses, as the exe has it, GOG 1.05: the
//! abilities given and taken, their passives, the cooldowns, the sustained modes, the gate that says whether an ability
//! may be used now, the lists a template and a save give; and the use-ability command that asks the gate), each the
//! description of the one test that checks it, a file a mechanism under `contract_tests/`. A test changes a creature as
//! a script does (the script commands, through [`run`]), as the engine's own callers do (a rule through [`rule`]: the
//! equip handler, the party's pack, a template's or a save's lists), or as the creature's client update does
//! ([`client_update`]), and reads what a script, the creature's event queue, the host or a save is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates` or `within N ms`, `for`, `until`, `before`, `after`, `never`, `in
//! this order`; a continuous value carries its tolerance (amounts and times to 1e-4: float bits do not matter, a
//! comparison, a truncation or an order does). Several cases of one requirement are one test with a named case table.
//! Every test is set up through this file's [`world`] and [`creature`] (and the named set-ups beside them), calls the
//! game through [`run`], [`rule`] and [`client_update`], and reads it through this file's readers, so a change to what
//! a rule is given, or to the world's shape, is made here.
//!
//! # Components
//!
//! A sentence's subject is one of these, each the module that holds the rule:
//!
//! - `the abilities`: `game/abilities/held.rs`, `giving.rs`, `lists.rs` (`CCCreatureStats`' abilities part: the four
//!   lists, `AddAbility`, `RemoveAbility`, the template's and the save's lists) and the script commands of them.
//! - `the passives`: `game/abilities/passives.rs` (`ApplyPassive`, `ReapplyPassivesForCondition`, the weapon style, the
//!   save's swap).
//! - `the cooldowns`: `game/abilities/cooldowns.rs` (`CooldownManager`, `CooldownEntry`) and its script commands.
//! - `the modal list`: `game/combat/modal.rs` (the stats' modal list, `ForScript_Engine_SetModalAbilityGUI`,
//!   `CheckModalAbilities`, `CCCreature::SwitchModalAbilityOff`, the interface's mode status).
//! - `the gate`: `game/abilities/gate.rs` (`CanUseAbility` and its use conditions).
//! - `the use-ability command`: `game/combat/ability.rs` and `game/cast/use_ability.rs` (`Commands::UseAbilityStart`,
//!   `UseAbilityPending`, `Conjure`, `UseAbility`, `UseAbilityEnd` and their sub-actions), lodged here until the
//!   commands' rollout.
//! - `the player's order`: `gui/explore_targeting.rs` and `game/combat/modal.rs`'s order entry (`GameModeExplore`'s
//!   `PerformAbility` 0x00711B50, `Orders::UseAbility` 0x007F6690), lodged here until the game modes' rollout.
//!
//! # Lodged here
//!
//! - lists.rs's GetAbilitiesDueToAOEs (the creature's region list), the world's or the creature's.
//! - level_up.rs: the level-up's ability records and prerequisites (`GuiAbilityRecords`, `IsAbilityAvailable`,
//!   `HasAbilityPrerequisites`), the interface's, until the interface's rollout.
//! - the use-ability command (above), the commands', until the commands' rollout.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled. A test that states Paragon's own side of an item is named by it.
//!
//! 1. A creature's timers while the game is paused: the page's contract 6 has them stand, on the creature sheet's
//!    account of `ClientAIMaster::UpdateObjectsPaused` 0x0064A100, which the abilities' sheets carry without a
//!    disassembly of their own. Paragon's `World::client_secs` answers none while paused, so `tick_cooldowns` takes
//!    nothing off. No requirement states it until 0x0064A100's skip of `AIUpdate` is checked in the disassembly or in the
//!    running game (SetCooldown, pause, unpause, GetRemainingCooldown).
//! 2. A passive's pairs against the top-up: each pair is finished, top-up and all, before the next (`ApplyPassive`
//!    0x0071B600, 0x0071B8FB). No case tells the orders apart: it needs a passive with health in Prop1 and again in
//!    Prop2, which no shipped row has as far as the tests go;
//!    passives::a_full_creature_stays_full_as_a_health_passive_goes_on asserts the one-pair case alone.
//!
//! The page's other departures (part 7) are closed on master: the template's passives go on inside the giving, in the
//! order given; a cooldown is time left; SetCooldown under the empty tag no longer reaches an item ability held under
//! its tag; the gate reads the conjure under way itself; a use-ability command queued with no script call in hand
//! (`World::add_command`) has its modal check made inside the queueing, as `CCObject::QueueCommand` 0x0073CD10 calls
//! `CheckModalAbilities(0, ability, 0)` at 0x0073CEF3
//! (modes::a_queued_use_asks_off_the_modes_of_its_group_inside_the_queueing).

use crate::game::abilities::giving::Acquisition;
use crate::game::abilities::held::AbilityType;
use crate::game::abilities::lists::saved_lists;
use crate::game::abilities::passives::WeaponStyle;
use crate::game::abilities::passives::saved_properties;
use crate::game::approach::Approach;
use crate::game::carrier::recorded::Recorded;
use crate::game::carry_out::sub_actions::Answer;
use crate::game::cast::use_ability::{CastPhase, Casting, Launched};
use crate::game::combat::CastRecord;
use crate::game::combat::ability::{
    ABILITY_CAST_IMPACT, AbilityRow, ITEM_TYPE, RESULT_SUCCESS, TARGET_FRIENDLY, TARGET_SELF, UseMoves,
};
use crate::game::commands::{CommandData, SUCCESSFUL, USE_ABILITY};
use crate::game::effects::EffectData;
use crate::game::items::{ItemData, ItemTemplate};
use crate::game::party::item_abilities::has_ability_source;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_ABILITY, ENGINE_SET_MODAL_ABILITY_GUI, GET_REMAINING_COOLDOWN, HAS_ABILITY, IS_MODAL_ABILITY_ACTIVE,
    REMOVE_ABILITY, SET_COOLDOWN,
};
use crate::scripting::commands::names::{
    GET_CURRENT_EVENT, GET_EVENT_OBJECT, SET_COMMAND_RESULT, SET_LOCAL_EVENT, SET_LOCAL_OBJECT,
};
use crate::scripting::events::EventData;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
use crate::tables::{abi_base, bitm_base, guitypes, passive_abilities};
use crate::test_support::TableRows;
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::set::CreatureProperties;
use crate::world::properties::{BASE, CURRENT, MODIFIER, PropertyValue, TOTAL};
use crate::world::state::object::ObjectType;
use std::collections::HashMap;
use std::sync::Arc;

mod cast;
mod conditions;
mod conjure;
mod cooldowns;
mod gate;
mod giving;
mod items;
mod level_up;
mod lists;
mod modes;
mod passives;
mod pending;
mod save;
mod start;

/// Talents with passives: one of armour and health, one conditional on dual weapons.
pub(super) const TOUGH: i32 = 10;
pub(super) const DUAL_FINESSE: i32 = 11;
/// A talent with no passive.
pub(super) const PLAIN_TALENT: i32 = 12;
/// A spell whose passive ends at an empty Prop2 (its Prop3 is never read), its Cost 10.
pub(super) const SPELL: i32 = 20;
pub(super) const SKILL: i32 = 30;
/// An item's ability (type 4).
pub(super) const POTION: i32 = 40;
/// An ability of type 0, and one abi_base has no row for.
pub(super) const UNTYPED: i32 = 50;
pub(super) const NO_ROW: i32 = 99;
/// A mode (a talent), and Blood Magic, whose being on excuses a cost (`CanUseAbility` 0x0071D03F).
pub(super) const MODE: i32 = 60;
pub(super) const BLOOD_MAGIC: i32 = crate::game::abilities::gate::BLOOD_MAGIC;

/// properties.gda's ids these tests use: health (7), mana or stamina (8), the attack (9), the armour (11), the
/// spellpower (33) and the fatigue, whose modifier raises a cost (41).
pub(super) const HEALTH: i32 = crate::game::combat::HEALTH;
pub(super) const MANA_STAMINA: i32 = crate::game::combat::MANA_STAMINA;
pub(super) const ATTACK: i32 = 9;
pub(super) const ARMOUR: i32 = 11;
pub(super) const SPELLPOWER: i32 = 33;
pub(super) const FATIGUE: i32 = crate::game::abilities::gate::FATIGUE;

/// bitm_base rows: a melee weapon (Type 2) and a shield (Type 3).
pub(super) const MELEE: i32 = 1;
pub(super) const SHIELD: i32 = 2;

/// EVENT_TYPE_ABILITY_ACQUIRED, queued to a creature an item's ability is given to (0x0071A450).
pub(super) const ABILITY_ACQUIRED: i32 = crate::game::abilities::giving::ABILITY_ACQUIRED;

/// abi_base, passive_abilities and bitm_base as the tests need them: the abilities above with their types, three
/// passives (row 1 armour 10 and health 20; row 2 the attack 5 on dual weapons alone; row 3 armour 1, an empty Prop2,
/// spellpower 50 in Prop3 never reached), the spell's Cost 10, and the two weapon bases.
pub(super) fn rows() -> TableRows {
    let mut rows = TableRows::default();
    for (ability, kind) in [
        (TOUGH, 1),
        (DUAL_FINESSE, 1),
        (PLAIN_TALENT, 1),
        (SPELL, 2),
        (SKILL, 3),
        (POTION, 4),
        (UNTYPED, 0),
        (MODE, 1),
        (BLOOD_MAGIC, 2),
    ] {
        rows = rows.int(abi_base::ID, "AbilityType", ability, kind);
    }
    rows.int(abi_base::ID, "Passive_ID", TOUGH, 1)
        .int(abi_base::ID, "Passive_ID", DUAL_FINESSE, 2)
        .int(abi_base::ID, "Passive_ID", SPELL, 3)
        .float(abi_base::ID, "Cost", SPELL, 10.0)
        .int(passive_abilities::ID, "Conditional", 1, 0)
        .int(passive_abilities::ID, "Prop1", 1, ARMOUR)
        .float(passive_abilities::ID, "Modifier1", 1, 10.0)
        .int(passive_abilities::ID, "Prop2", 1, HEALTH)
        .float(passive_abilities::ID, "Modifier2", 1, 20.0)
        .int(passive_abilities::ID, "Conditional", 2, 8)
        .int(passive_abilities::ID, "Prop1", 2, ATTACK)
        .float(passive_abilities::ID, "Modifier1", 2, 5.0)
        .int(passive_abilities::ID, "Conditional", 3, 0)
        .int(passive_abilities::ID, "Prop1", 3, ARMOUR)
        .float(passive_abilities::ID, "Modifier1", 3, 1.0)
        .int(passive_abilities::ID, "Prop2", 3, 0)
        .int(passive_abilities::ID, "Prop3", 3, SPELLPOWER)
        .float(passive_abilities::ID, "Modifier3", 3, 50.0)
        .int(bitm_base::ID, "Type", MELEE, 2)
        .int(bitm_base::ID, "Type", SHIELD, 3)
}

// ---------------------------------------------------------------------------------------------------------------------
// Set-ups.

/// A world, its area, and the hero in it, inactive.
pub(super) fn world() -> (World, u32) {
    crate::test_support::world()
}

/// A creature of group 0 at the origin of `area`, holding no ability, as its template's load leaves it.
pub(super) fn creature(w: &mut World, area: u32) -> u32 {
    crate::test_support::creature(w, area, 0, Vec3::ZERO)
}

/// A world with one creature in its area: the set-up most requirements start from.
pub(super) fn scene() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area);
    (w, c)
}

/// An item tagged `tag`, held by nothing, of base `base`, a stack of one, as a template's make leaves it.
pub(super) fn item(w: &mut World, tag: &str, base: i32) -> u32 {
    let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(i).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item: base,
        stack: 1,
        ..Default::default()
    }));
    i
}

/// Health at `current` of a maximum of `max`, as a script's SetCreatureProperty writes them.
pub(super) fn health(w: &mut World, c: u32, max: f32, current: f32) {
    rule(w, |f| {
        crate::world::creature::life::set_property(&mut f.game, c, HEALTH, BASE, max);
        crate::world::creature::life::set_property(&mut f.game, c, HEALTH, CURRENT, current);
    });
}

/// Mana or stamina at `current` of a maximum of `max`, as a script's SetCreatureProperty writes them.
pub(super) fn mana(w: &mut World, c: u32, max: f32, current: f32) {
    rule(w, |f| {
        crate::world::creature::life::set_property(&mut f.game, c, MANA_STAMINA, BASE, max);
        crate::world::creature::life::set_property(&mut f.game, c, MANA_STAMINA, CURRENT, current);
    });
}

/// `amount` added to property `p`'s modifier, as an effect's apply adds it (`AddModifier` 0x0071B2D0).
pub(super) fn add_modifier(w: &mut World, c: u32, p: i32, amount: f32) {
    rule(w, |f| {
        crate::world::creature::life::update_property(&mut f.game, c, p, MODIFIER, amount)
    });
}

/// An item of base `base` put in `slot` of `c`, then the equip handler's call (`ReapplyPassivesForCondition`
/// 0x0071B970 from `OnItemEquipped`).
pub(super) fn wield(w: &mut World, c: u32, slot: i32, base: i32) {
    in_hand(w, c, slot, base);
    rule(w, |f| {
        crate::game::abilities::passives::reapply_passives_for_weapons(&mut f.game, c)
    });
}

/// An item of base `base` in `slot` of `c`, as a template's equipment leaves it, no handler called.
pub(super) fn in_hand(w: &mut World, c: u32, slot: i32, base: i32) {
    let i = item(w, "i", base);
    w.holdings_mut(c).unwrap().equipped.insert(slot, i);
}

/// `c`'s modal list as a save's load leaves it, without the list's writer; an object of another class has no list.
pub(super) fn in_modes(w: &mut World, c: u32, modes: &[i32]) {
    if let Some(c) = w.creature_mut(c) {
        c.modal = modes.to_vec();
    }
}

/// `c` given party data (a quickbar), as joining the party pool gives it (0x0071CCD0).
pub(super) fn party_data(w: &mut World, c: u32) {
    w.interface.quickbars.insert(c, Default::default());
}

/// A use-ability command of `ability` queued at the back of `c`'s list.
pub(super) fn queue_use(w: &mut World, c: u32, ability: i32) {
    w.add_command(
        c,
        crate::game::commands::CommandData {
            kind: crate::game::commands::USE_ABILITY,
            ints: vec![ability],
            ..Default::default()
        },
    );
}

/// A wait command begun on `c` by its commands' step: a command under way.
pub(super) fn doing_wait(w: &mut World, c: u32) {
    queue_wait(w, c);
    w.start_next(c, &crate::game::NoTables);
}

/// A wait command queued at the back of `c`'s list and not begun.
pub(super) fn queue_wait(w: &mut World, c: u32) {
    w.add_command(
        c,
        crate::game::commands::CommandData {
            kind: crate::game::commands::WAIT,
            floats: vec![1.0],
            ..Default::default()
        },
    );
}

/// `c`'s own script named `name`, as its template gives it.
pub(super) fn with_script(w: &mut World, c: u32, name: &str) {
    w.script_state_mut(c).unwrap().script = name.into();
}

/// `c`'s appearance, the apr_base row its template names.
pub(super) fn of_appearance(w: &mut World, c: u32, row: i32) {
    w.model_state_mut(c).unwrap().appearance = row;
}

/// An effect held by `c`, as its apply or a save's load leaves it.
pub(super) fn give_effect(w: &mut World, c: u32, effect: crate::game::effects::EffectData) {
    w.effects_mut(c).unwrap().push(effect);
}

/// An item's ability `ability` the party's pack holds for `c` under `tag` from `item` (the interface's item instance,
/// `CCParty::AddInstancesToStats` 0x0062A8A0).
pub(super) fn item_instance(w: &mut World, c: u32, ability: i32, tag: &str, item: u32) {
    w.party_state
        .item_abilities
        .entry(c)
        .or_default()
        .push(crate::game::party::item_abilities::ItemInstance {
            ability,
            tag: tag.into(),
            item,
        });
}

// ---------------------------------------------------------------------------------------------------------------------
// Calls: a script command, a rule, an update, the player's order.

/// The player's order of `ability` for `c` (`Orders::UseAbility` 0x007F6690) while the ability is listed as a mode: the
/// switch-off asked at once and no command queued; false where the ability is not listed (the order queues its use).
pub(super) fn order_mode_off(w: &mut World, rows: &TableRows, scripts: &mut Scripts, c: u32, ability: i32) -> bool {
    let (asked, log) = crate::game::combat::modal::order_modal_off(w, scripts, rows, c, ability);
    assert!(log.is_empty(), "{log:?}");
    asked
}

/// The player's order queueing `command` on `c` (`CCObject::QueueCommand` 0x0073CD10 inside the order).
pub(super) fn order_command(
    w: &mut World,
    rows: &TableRows,
    scripts: &mut Scripts,
    c: u32,
    command: crate::game::commands::CommandData,
) -> bool {
    let (queued, log) = crate::game::combat::modal::queue_player_command_now(w, scripts, rows, c, command);
    assert!(log.is_empty(), "{log:?}");
    queued
}

/// The scripts a test's world loads, by name (an object's script, an event's handler).
#[derive(Default)]
pub(super) struct Scripts(pub(super) HashMap<String, Arc<Script>>);

impl crate::scripting::events::Scripts for Scripts {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

impl Scripts {
    /// The scripts with `script` loaded under its name.
    pub(super) fn with(mut self, script: Arc<Script>) -> Self {
        self.0.insert(script.name.to_string(), script);
        self
    }
}

/// A script named `name` of `ops`, then a return.
pub(super) fn script(name: &str, mut ops: Vec<Op>) -> Arc<Script> {
    ops.push(Op::Retn);
    Arc::new(Script::assemble(name, ops))
}

/// A script command run by `caller` (the script's OBJECT_SELF) with `rows` for its tables and `scripts` loaded, `cells`
/// pushed the first first as `args` arguments (a vector is three cells and one argument), as a script's ACTION runs it:
/// what it left on the stack, or the script's failure (a pop that fails aborts it).
pub(super) fn try_run(
    w: &mut World,
    rows: &TableRows,
    scripts: Option<&mut Scripts>,
    caller: u32,
    command: u16,
    cells: &[Value],
    args: u8,
) -> Result<Vec<Value>, String> {
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    let script = script("test", ops);
    let mut machine = Machine::default();
    machine.caller = caller;
    rule_in(w, rows, scripts, |f| machine.run(&script, f)).map_err(|e| format!("{e:?}"))?;
    Ok(machine.stack().to_vec())
}

/// A script command run by `caller` with `rows` for its tables and `scripts` loaded, its arguments the first first;
/// what it left on the stack.
pub(super) fn run_in(
    w: &mut World,
    rows: &TableRows,
    scripts: Option<&mut Scripts>,
    caller: u32,
    command: u16,
    args: &[Value],
) -> Vec<Value> {
    try_run(w, rows, scripts, caller, command, args, args.len() as u8).unwrap()
}

/// A script command whose pops may fail, run with `rows`: what it left on the stack, or the script's failure.
pub(super) fn attempt(w: &mut World, rows: &TableRows, command: u16, args: &[Value]) -> Result<Vec<Value>, String> {
    try_run(w, rows, None, OBJECT_INVALID, command, args, args.len() as u8)
}

/// [`run_with`] with the argument count given apart from the cells (a vector is three cells and one argument).
pub(super) fn run_counted(w: &mut World, rows: &TableRows, command: u16, cells: &[Value], args: u8) -> Vec<Value> {
    try_run(w, rows, None, OBJECT_INVALID, command, cells, args).unwrap()
}

/// A script command run by `caller` with `rows` for its tables; what it left on the stack.
pub(super) fn run_with(w: &mut World, rows: &TableRows, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    run_in(w, rows, None, caller, command, args)
}

/// A script command run with [`rows`] by no caller; what it left on the stack.
pub(super) fn run(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    run_with(w, &rows(), OBJECT_INVALID, command, args)
}

/// A rule of the game called as the engine calls it, with `data` for its tables (none, as a host's step calls it; a
/// level's sight rays among them) and `scripts` loaded: the one place a test makes the game's call context.
pub(super) fn rule_on<T>(
    w: &mut World,
    data: Option<&dyn crate::world::game::Data>,
    scripts: Option<&mut Scripts>,
    call: impl FnOnce(&mut Functions<'_>) -> T,
) -> T {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data;
    if let Some(scripts) = scripts {
        f.game.scripts = Some(scripts);
    }
    call(&mut f)
}

/// A rule of the game called as the engine calls it, with `rows` for its tables and `scripts` loaded.
pub(super) fn rule_in<T>(
    w: &mut World,
    rows: &TableRows,
    scripts: Option<&mut Scripts>,
    call: impl FnOnce(&mut Functions<'_>) -> T,
) -> T {
    rule_on(w, Some(rows), scripts, call)
}

/// A rule of the game called as the engine calls it, with `rows` for its tables.
pub(super) fn rule_with<T>(w: &mut World, rows: &TableRows, call: impl FnOnce(&mut Functions<'_>) -> T) -> T {
    rule_in(w, rows, None, call)
}

/// A rule of the game called as the engine calls it, with [`rows`].
pub(super) fn rule<T>(w: &mut World, call: impl FnOnce(&mut Functions<'_>) -> T) -> T {
    rule_with(w, &rows(), call)
}

/// One client update of `c` of `seconds` (`CCCreature::AIUpdate` 0x006BD4D0 calling `TickCooldowns` at 0x006BD6A2).
pub(super) fn client_update(w: &mut World, c: u32, seconds: f32) {
    w.slice.set_client_pass([(c, Some(seconds))]);
    crate::world::properties::tick_cooldowns(w, seconds);
}

/// A frame of `seconds` in which `c`'s client update was throttled (its time gathered for a later update).
pub(super) fn throttled_update(w: &mut World, c: u32, seconds: f32) {
    w.slice.set_client_pass([(c, None)]);
    crate::world::properties::tick_cooldowns(w, seconds);
}

// ---------------------------------------------------------------------------------------------------------------------
// The script commands the requirements use most.

/// The scripts' AddAbility of `ability` to `c`.
pub(super) fn give(w: &mut World, c: u32, ability: i32) {
    run(w, ADD_ABILITY, &[O(c), I(ability)]);
}

/// The scripts' RemoveAbility of `ability` from `c`.
pub(super) fn take(w: &mut World, c: u32, ability: i32) {
    run(w, REMOVE_ABILITY, &[O(c), I(ability)]);
}

/// An item's ability given to `c` with `item`, as the party's pack gives it (`AddAbility` 0x0071EAC0 with the item).
pub(super) fn give_with_item(w: &mut World, c: u32, ability: i32, item: u32) {
    rule(w, |f| {
        crate::game::abilities::giving::add_ability(&mut f.game, c, ability, Some(item), Acquisition::Live)
    });
}

/// The scripts' SetCooldown of `ability` under `tag` for `seconds`.
pub(super) fn set_cooldown(w: &mut World, c: u32, ability: i32, seconds: f32, tag: &str) {
    run(
        w,
        SET_COOLDOWN,
        &[O(c), I(ability), F(seconds), Value::String(tag.into())],
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// Readers: what a script, the event queue or the host reads.

/// HasAbility of `ability` on `c`, as a script reads it.
pub(super) fn has(w: &mut World, c: u32, ability: i32) -> bool {
    run(w, HAS_ABILITY, &[O(c), I(ability)]) == [I(1)]
}

/// `c`'s list of abilities of `kind`, in order.
pub(super) fn held(w: &World, c: u32, kind: AbilityType) -> Vec<i32> {
    w.abilities(c).unwrap().of_type(kind).to_vec()
}

/// Property `p`'s modifier on `c`.
pub(super) fn modifier(w: &World, c: u32, p: i32) -> f32 {
    w.property(c, p, MODIFIER)
}

/// Property `p`'s current on `c`.
pub(super) fn current(w: &World, c: u32, p: i32) -> f32 {
    w.property(c, p, CURRENT)
}

/// GetRemainingCooldown of `ability` under `tag` on `c`, as a script reads it.
pub(super) fn left(w: &mut World, c: u32, ability: i32, tag: &str) -> f32 {
    match run(
        w,
        GET_REMAINING_COOLDOWN,
        &[O(c), I(ability), Value::String(tag.into())],
    )[..]
    {
        [F(left)] => left,
        ref other => panic!("{other:?}"),
    }
}

/// IsModalAbilityActive of `ability` on `c`, as a script reads it.
pub(super) fn mode_on(w: &mut World, c: u32, ability: i32) -> bool {
    run(w, IS_MODAL_ABILITY_ACTIVE, &[O(c), I(ability)]) == [I(1)]
}

/// `c`'s modal list, in order; an object of another class has none.
pub(super) fn modes(w: &World, c: u32) -> Vec<i32> {
    w.get(c)
        .unwrap()
        .creature_data()
        .map_or_else(Vec::new, |c| c.modal.clone())
}

/// The kinds of `c`'s queued commands, in order.
pub(super) fn queued(w: &World, c: u32) -> Vec<i32> {
    w.orders(c).unwrap().commands.iter().map(|cmd| cmd.kind).collect()
}

/// The abilities of `c`'s queued use-ability commands, in order.
pub(super) fn queued_uses(w: &World, c: u32) -> Vec<i32> {
    w.orders(c)
        .unwrap()
        .commands
        .iter()
        .filter(|cmd| cmd.kind == crate::game::commands::USE_ABILITY)
        .filter_map(|cmd| cmd.ints.first().copied())
        .collect()
}

/// The events queued, in order, taken: (to whom, kind, object 0, ints).
pub(super) fn told(w: &mut World) -> Vec<(u32, i32, u32, Vec<i32>)> {
    crate::test_support::events(w)
}

/// The events of `kind` queued, in order, taken: (to whom, ints).
pub(super) fn told_of(w: &mut World, kind: i32) -> Vec<(u32, Vec<i32>)> {
    told(w)
        .into_iter()
        .filter(|e| e.1 == kind)
        .map(|e| (e.0, e.3))
        .collect()
}

/// `c`'s local int `name`, as a script's GetLocalInt reads it.
pub(super) fn local_int(w: &World, c: u32, name: &str) -> Option<i32> {
    w.script_state(c).unwrap().locals.ints.get(name).copied()
}

/// `c`'s local object `name`, as a script's GetLocalObject reads it.
pub(super) fn local_object(w: &World, c: u32, name: &str) -> Option<u32> {
    w.script_state(c).unwrap().locals.objects.get(name).copied()
}

/// A play-animation command of a mode's blend tree queued on a creature: its animations row (0x88 on, 0x89 off), the
/// tree's kind (`ApplyAnimationTree`'s, the command's data int 1), the tree's name, and whether it is static.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TreeCommand {
    pub(super) row: i32,
    pub(super) kind: i32,
    pub(super) tree: String,
    pub(super) is_static: bool,
}

/// The play-animation commands of blend trees queued on `c`, in queue order.
pub(super) fn tree_commands(w: &World, c: u32) -> Vec<TreeCommand> {
    w.orders(c)
        .unwrap()
        .commands
        .iter()
        .filter(|cmd| cmd.kind == crate::game::commands::PLAY_ANIMATION)
        .map(|cmd| TreeCommand {
            row: cmd.ints[0],
            kind: cmd.ints[crate::game::combat::modal::TREE_KIND_INT],
            tree: cmd.strings.first().cloned().unwrap_or_default(),
            is_static: cmd.is_static,
        })
        .collect()
}

/// The blend trees taken off `c` at once for the host (`ApplyAnimationTree(creature, 2, tree, 0)`), in order, taken; an
/// object of another class has none.
pub(super) fn trees_off_at_once(w: &mut World, c: u32) -> Vec<String> {
    w.creature_mut(c)
        .map(|c| std::mem::take(&mut c.blend_tree_changes))
        .unwrap_or_default()
        .into_iter()
        .map(|change| change.tree)
        .collect()
}

/// The mode statuses the interface was told for `c` (`SetAbilityGuiAttribute` 0x00719A40), as `(ability, value)`; an
/// object of another class is told none.
pub(super) fn interface_told(w: &World, c: u32) -> Vec<(i32, i32)> {
    w.creature(c)
        .into_iter()
        .flat_map(|c| c.ability_gui.iter())
        .map(|told| (told.ability, told.value))
        .collect()
}

/// The status the player's order reads of `ability`'s instance on `c` (`IsModeOn` 0x0071A1A0): -1 with no instance.
pub(super) fn mode_status(w: &World, rows: &TableRows, c: u32, ability: i32) -> i32 {
    crate::game::combat::modal::is_mode_on(w, rows, c, ability)
}

/// Whether the player's order takes `ability` as a mode on for `c` (`IsModeOn` answering 1).
pub(super) fn order_sees_on(w: &World, rows: &TableRows, c: u32, ability: i32) -> bool {
    crate::game::combat::modal::order_sees_mode_on(w, rows, c, ability)
}

/// The interface's status of `ability`'s instance on `c` stored as `value`, as the use's pending step stores its 0
/// (0x007A858A) or the modal list its switch (`SetAbilityGuiAttribute` 0x00719A40).
pub(super) fn stored_status(w: &mut World, c: u32, ability: i32, value: i32) {
    w.get_mut(c)
        .unwrap()
        .set_ability_gui_attribute(true, true, ability, value);
}

// ---------------------------------------------------------------------------------------------------------------------
// From the giving requirements.

/// A placeable at the origin of `area`, as an area's load makes it.
pub(super) fn placeable(w: &mut World, area: u32) -> u32 {
    w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO)
}

/// `ability` put straight in `o`'s list of `kind`, past every command's test, as a save's lists or an engine call that
/// asks nothing leave it.
pub(super) fn listed(w: &mut World, o: u32, kind: AbilityType, ability: i32) {
    w.abilities_mut(o).unwrap().give(kind, ability);
}

/// Every ability `o` holds, the four lists in the order each was given.
pub(super) fn in_order(w: &World, o: u32) -> Vec<i32> {
    w.abilities(o).unwrap().iter().copied().collect()
}

/// The alerts queued for the interface, in order, taken.
pub(super) fn alerts(w: &mut World) -> Vec<crate::gui::AlertRequest> {
    crate::gui::interface_queues::take_alert_requests(w)
}

/// The animation-tree orders `c` has asked of the host, in order.
pub(super) fn tree_orders(w: &World, c: u32) -> Vec<crate::world::properties::TreeOrder> {
    crate::test_support::creature_data(w.get(c).unwrap())
        .tree_orders
        .clone()
}

/// `c` given party data with `slots` ((bar, slot), ability) on its bars, as the interface leaves them.
pub(super) fn on_bars(w: &mut World, c: u32, slots: &[((i32, i32), i32)]) {
    crate::gui::quickbar::ensure_party_data(w, c);
    let bar = w.interface.quickbars.get_mut(&c).unwrap();
    for &(at, ability) in slots {
        bar.slots.insert(at, crate::gui::quickbar::QuickSlot::ability(ability));
    }
}

/// The (bar, slot)s of `c`'s quickbars that hold `ability`, sorted.
pub(super) fn slots_of(w: &World, c: u32, ability: i32) -> Vec<(i32, i32)> {
    let mut at: Vec<(i32, i32)> = w.interface.quickbars[&c]
        .slots
        .iter()
        .filter(|(_, s)| s.ability == ability)
        .map(|(k, _)| *k)
        .collect();
    at.sort_unstable();
    at
}

// ---------------------------------------------------------------------------------------------------------------------
// From the passives requirements.

/// `c` standing at `style`, as the last equip that changed its hands left it.
pub(super) fn standing_at(w: &mut World, c: u32, style: WeaponStyle) {
    w.abilities_mut(c).unwrap().stand_at(style);
}

/// The weapon style `c`'s passives stand at.
pub(super) fn style(w: &World, c: u32) -> WeaponStyle {
    w.abilities(c).unwrap().weapon_style()
}

/// Property `p`'s total on `c`.
pub(super) fn total(w: &World, c: u32, p: i32) -> f32 {
    w.property(c, p, TOTAL)
}

/// Property `p`'s base on `c`.
pub(super) fn base_value(w: &World, c: u32, p: i32) -> f32 {
    w.property(c, p, BASE)
}

/// Whether `c` is dead, as IsDead reads it.
pub(super) fn dead(w: &World, c: u32) -> bool {
    w.is_dead(c)
}

/// How many death-duration effects `c` holds.
pub(super) fn death_effects(w: &World, c: u32) -> usize {
    let death = crate::game::effects::DURATION_DEATH;
    w.effects(c)
        .unwrap()
        .iter()
        .filter(|e| e.duration_type == death)
        .count()
}

/// An item of base `base` put in `c`'s backpack, as a template's inventory leaves it.
pub(super) fn carried_item(w: &mut World, c: u32, base: i32) -> u32 {
    let i = item(w, "i", base);
    rule(w, |f| crate::game::items::inventory::put_in(&mut f.game, c, i));
    i
}

/// `i` put straight in `slot` of `o`'s active set, past the equip, as a template's equipment leaves it.
pub(super) fn in_slot(w: &mut World, o: u32, slot: i32, i: u32) {
    w.holdings_mut(o).unwrap().equipped.insert(slot, i);
}

/// The equip of `i` into `slot` of `c`'s active set (`CCCreature::Equip` 0x006BC7F0), with `rows`.
pub(super) fn equip(w: &mut World, rows: &TableRows, c: u32, i: u32, slot: i32) {
    assert!(
        rule_with(w, rows, |f| crate::game::items::equipment::equip(
            &mut f.game,
            c,
            i,
            slot,
            -1
        )),
        "the equip was refused"
    );
}

/// The unequip of `i` from `c` (`CCCreature::Unequip` 0x006B7690), with `rows`.
pub(super) fn unequip(w: &mut World, rows: &TableRows, c: u32, i: u32) {
    assert!(
        rule_with(w, rows, |f| crate::game::items::equipment::unequip(&mut f.game, c, i)),
        "the unequip was refused"
    );
}

// ---------------------------------------------------------------------------------------------------------------------
// From the cooldowns requirements.

/// The fraction left of `c`'s timer under (ability, tag), as the interface binds it; 0 for none.
pub(super) fn fraction(w: &World, c: u32, ability: i32, tag: &str) -> f32 {
    let cooldowns = w.abilities(c).unwrap().cooldowns();
    let entry = cooldowns
        .entries()
        .iter()
        .find(|e| e.ability() == ability && e.tag().eq_ignore_ascii_case(tag));
    entry.map_or(0.0, |e| e.fraction())
}

/// How many timers `c` keeps, idle, running or orphaned.
pub(super) fn timers(w: &World, c: u32) -> usize {
    w.abilities(c).unwrap().cooldowns().entries().len()
}

/// `o`'s timer under (ability, tag) running with `left` of `duration` seconds, as earlier updates left it, for a
/// duration no script's SetCooldown gives.
pub(super) fn running(w: &mut World, o: u32, ability: i32, tag: &str, left: f32, duration: f32) {
    w.abilities_mut(o)
        .unwrap()
        .cooldowns_mut()
        .running(ability, tag, left, duration);
}

/// `c` of a combatant type other than 0, as its template gives it.
pub(super) fn not_a_combatant(w: &mut World, c: u32) {
    crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
        .profile
        .combatant = 1;
}

/// `c` a participant of a conversation (the dialogue's frozen set).
pub(super) fn talking(w: &mut World, c: u32) {
    w.frozen.insert(c);
}

// ---------------------------------------------------------------------------------------------------------------------
// From the lists requirements.

/// `abilities` put in `o`'s lists by their table types in `rows`, in that order, past every command's test.
pub(super) fn holding(w: &mut World, rows: &TableRows, o: u32, abilities: &[i32]) {
    for &a in abilities {
        w.abilities_mut(o).unwrap().give_by_table(rows, a);
    }
}

/// The ints of a script's int array, as a script reads them.
pub(super) fn ints(stack: &[Value]) -> Vec<i32> {
    match stack {
        [Value::Array(crate::game::combat::INTS, v)] => v
            .to_vec()
            .into_iter()
            .map(|x| if let I(i) = x { i } else { panic!("{x:?}") })
            .collect(),
        other => panic!("not one int array: {other:?}"),
    }
}

/// `c`'s party data gone, as leaving the party pool takes it (`GetStats` 0x0069FE20 then answers none).
pub(super) fn no_party_data(w: &mut World, c: u32) {
    w.interface.quickbars.remove(&c);
}

// ---------------------------------------------------------------------------------------------------------------------
// From the save requirements.

/// `c` as a save writes it: its properties with the passives swapped for no style (`SaveToStruct` 0x0071BA40).
pub(super) fn as_saved(w: &World, rows: &TableRows, c: u32) -> CreatureProperties {
    saved_properties(rows, w.abilities(c).unwrap(), w.properties(c).unwrap())
}

/// A value of property `p` of an object's properties as written, `kind` the value kind.
pub(super) fn written(properties: &CreatureProperties, p: i32, kind: PropertyValue) -> f32 {
    properties.value(p, kind)
}

/// The lists a save writes of `c`'s abilities: talents, spells, skills.
pub(super) fn lists_written(w: &World, c: u32) -> [Vec<i32>; 3] {
    saved_lists(w.abilities(c).unwrap())
}

/// `c`'s properties put back from a save's own list, each (property, modifier) with a base of 0
/// (`CreatureProperties::Load`).
pub(super) fn restored_modifiers(w: &mut World, c: u32, modifiers: &[(i32, f32)]) {
    use crate::world::properties::property::SavedProperty;
    use crate::world::properties::set::List;
    let saved: Vec<SavedProperty> = modifiers
        .iter()
        .filter_map(|&(p, modifier)| match List::of(p)? {
            (List::Own, index) => Some(SavedProperty {
                index: index as i32,
                modifier,
                ..Default::default()
            }),
            _ => None,
        })
        .collect();
    crate::world::properties::save::load(w, c, &saved, &[], &[]);
}

// ---------------------------------------------------------------------------------------------------------------------
// From the gate requirements.

/// `c` of class `class` (property 27's base), as its template or SetClass leaves it.
pub(super) fn of_class(w: &mut World, c: u32, class: i32) {
    w.properties_mut(c)
        .unwrap()
        .store(crate::game::abilities::gate::CURRENT_CLASS, BASE, class as f32);
}

/// `c`'s mana or stamina current stored as `current`, as a script's write leaves it, no maximum asked.
pub(super) fn stored_mana(w: &mut World, c: u32, current: f32) {
    w.properties_mut(c).unwrap().store(MANA_STAMINA, CURRENT, current);
}

/// `c`'s fatigue (property 41) with `base` and `modifier`, as its effects leave it.
pub(super) fn fatigued(w: &mut World, c: u32, base: f32, modifier: f32) {
    let o = w.properties_mut(c).unwrap();
    o.store(FATIGUE, BASE, base);
    o.store(FATIGUE, MODIFIER, modifier);
}

/// `c`'s use-ability command in its conjure of `ability`, as its conjure sub-action leaves it.
pub(super) fn conjuring(w: &mut World, c: u32, ability: i32) {
    crate::game::abilities::gate::conjuring_for_test(w, c, ability);
}

/// `c` given follower state `state` (1 active, 2 available, 0 none), as a script's SetFollowerState leaves it.
pub(super) fn follower(w: &mut World, c: u32, state: i32) {
    crate::game::party::membership::set_follower_state(w, c, state);
}

/// An effect on `o` whose flags are `flags`, valid or not, as its apply (or its removal under way) leaves it.
pub(super) fn flagged(w: &mut World, o: u32, flags: i32, invalid: bool) {
    give_effect(
        w,
        o,
        EffectData {
            kind: 1000,
            flags,
            invalid,
            ..Default::default()
        },
    );
}

/// `item` damaged, as a fight or a script leaves it.
pub(super) fn damaged(w: &mut World, item: u32) {
    w.get_mut(item).unwrap().item.as_mut().unwrap().damaged = true;
}

/// Whether `c` has a source of `ability` under `tag` (and of `item`, given), as `HasAbilitySource` answers.
pub(super) fn source(w: &World, c: u32, ability: i32, tag: &str, item: Option<u32>) -> bool {
    has_ability_source(w, c, ability, tag, item)
}

// ---------------------------------------------------------------------------------------------------------------------
// From the conditions requirements.

/// The area `o` stands in.
pub(super) fn area_of(w: &World, o: u32) -> u32 {
    w.place(o).unwrap().area
}

/// `o` in its conjure of `ability` (its list's front step the conjure), or out of it with no step left (`None`), as the
/// use's steps leave a creature; on an object that is no creature, the same list as a load could leave it.
pub(super) fn conjure_state(w: &mut World, o: u32, ability: Option<i32>) {
    match ability {
        Some(ability) => conjuring(w, o, ability),
        None => w.orders_mut(o).unwrap().sub_actions = crate::game::carry_out::SubActionList::default(),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// From the pending requirements.

/// A use of `ability` at `target` begun on `c` by its commands' step.
pub(super) fn using(w: &mut World, c: u32, ability: i32, target: u32) {
    w.add_command(
        c,
        CommandData {
            kind: USE_ABILITY,
            ints: vec![ability],
            floats: vec![-1.0],
            objects: vec![target],
            ..CommandData::default()
        },
    );
    w.start_next(c, &crate::game::NoTables);
}

/// The command result `c`'s last command left (`CCCreature` +0xC30), as an earlier command's answer leaves it.
pub(super) fn earlier_result(w: &mut World, c: u32, result: i32) {
    w.orders_mut(c).unwrap().command_result = result;
}

/// The event `c`'s script kept as its local `name` (SetLocalEvent), if any.
pub(super) fn local_event(w: &World, c: u32, name: &str) -> Option<EventData> {
    w.script_state(c).unwrap().locals.events.get(name).cloned()
}

/// `c`'s cast record, as its use's start leaves it.
pub(super) fn cast_record(w: &mut World, c: u32, record: CastRecord) {
    crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).cast = record;
}

/// The events due now, in order, taken: (to whom, kind, objects).
pub(super) fn due(w: &mut World) -> Vec<(u32, i32, Vec<u32>)> {
    std::iter::from_fn(|| w.next_due_to())
        .map(|(to, q)| (to, q.event.kind, q.event.data.objects().to_vec()))
        .collect()
}

/// `c`'s command ended with `status` by its last sub-action (`Commands::Complete`).
pub(super) fn complete_use(w: &mut World, c: u32, status: i32) {
    w.complete(c, status);
}

/// The world's clock at `now` seconds, as the frames before left it.
pub(super) fn at_time(w: &mut World, now: f64) {
    w.clock_mut().now = now;
}

/// One step of the commands (`StepCommands` 0x0073D320's head).
pub(super) fn step_commands(w: &mut World) {
    w.advance_step();
}

// ---------------------------------------------------------------------------------------------------------------------
// From the items requirements.

/// The creatures `item` is reserved for, in order (`CItem` reservations).
pub(super) fn reservations(w: &World, item: u32) -> Vec<u32> {
    w.get(item).unwrap().item.as_ref().unwrap().reservations.clone()
}

/// `item` reserved for `by`, in order, as earlier uses left it.
pub(super) fn reserved_for(w: &mut World, item: u32, by: &[u32]) {
    w.get_mut(item).unwrap().item.as_mut().unwrap().reservations = by.to_vec();
}

/// `item` owned by `owner` (a creature, or the party object), as a pick-up or a give leaves it.
pub(super) fn owned_by(w: &mut World, item: u32, owner: u32) {
    w.get_mut(item).unwrap().item.as_mut().unwrap().owner = owner;
}

/// `item` given `ability`, as its template's ability property gives it (-1 none).
pub(super) fn with_ability(w: &mut World, item: u32, ability: i32) {
    w.get_mut(item).unwrap().item.as_mut().unwrap().ability = ability;
}

/// An item tagged `tag` of `ability`, a stack of one, put at the end of `holder`'s backpack.
pub(super) fn ability_item(w: &mut World, holder: u32, tag: &str, ability: i32) -> u32 {
    let i = owned_item(w, holder, 1, ability, tag, None);
    w.holdings_mut(holder).unwrap().inventory.push(i);
    i
}

/// `item` taken out of `holder`'s backpack and put in its main hand, as an equip leaves it.
pub(super) fn worn_instead(w: &mut World, holder: u32, item: u32) {
    w.holdings_mut(holder).unwrap().inventory.retain(|&i| i != item);
    in_slot(w, holder, crate::game::items::SLOT_MAIN, item);
}

/// The command at the head of `c`'s queue.
pub(super) fn next_command(w: &World, c: u32) -> Option<CommandData> {
    w.orders(c).unwrap().commands.front().cloned()
}

/// Whether `c` has party data (a quickbar) and the interface's auto-level-up flag.
pub(super) fn party_data_held(w: &World, c: u32) -> (bool, bool) {
    (
        w.interface.quickbars.contains_key(&c),
        w.interface.auto_level_up.contains_key(&c),
    )
}

/// `c` given the interface's auto-level-up flag, as the level-up screen leaves it.
pub(super) fn auto_level_up(w: &mut World, c: u32) {
    w.interface.auto_level_up.insert(c, 1);
}

/// Whether the party holds item instances for `c`.
pub(super) fn has_instances(w: &World, c: u32) -> bool {
    w.party_state.item_abilities.contains_key(&c)
}

/// The party's Survival rank as its tracking last worked it out.
pub(super) fn survival_rank(w: &World) -> i32 {
    w.survival.rank
}

/// The party's Survival rank left stale at `rank`, as before a change it has not worked out.
pub(super) fn stale_survival(w: &mut World, rank: i32) {
    w.survival.rank = rank;
}

// ---------------------------------------------------------------------------------------------------------------------
// From the start requirements.

/// `o` of `group`, its reaction override `over` where one is given, as its template and a script's
/// SetReactionOverride leave it.
pub(super) fn in_group(w: &mut World, o: u32, group: i32, over: Option<i32>) {
    let side = &mut w.standing_mut(o).unwrap().allegiance;
    side.group = group;
    if let Some(over) = over {
        side.reaction_override = Some(over);
    }
}

/// `o`'s current health written as `health`, past every notice, as a save's load leaves it.
pub(super) fn at_health(w: &mut World, o: u32, health: f32) {
    crate::test_support::set_health(w, o, health);
}

/// `c`'s attack target, as GetAttackTarget reads it.
pub(super) fn attack_target(w: &World, c: u32) -> Option<u32> {
    crate::test_support::creature_data(w.get(c).unwrap())
        .combat
        .attack_target()
}

/// `c`'s effect `id` as the conjure's add leaves it: (kind, ability, duration in ms, held, the row shown).
pub(super) fn conjure_effect(w: &World, c: u32, id: i32) -> Option<(i32, i32, i32, bool, Option<i32>)> {
    w.effects(c)
        .unwrap()
        .iter()
        .find(|e| e.id == id)
        .map(|e| (e.kind, e.ability, e.duration_ms, e.held(), e.shown_row()))
}

/// `item` put in `c`'s backpack, as a template's inventory leaves it.
pub(super) fn in_backpack(w: &mut World, c: u32, item: u32) {
    w.holdings_mut(c).unwrap().inventory.push(item);
}

/// `o` placed at `at`, as an area's load or a move leaves it.
pub(super) fn placed_at(w: &mut World, o: u32, at: Vec3) {
    w.place_mut(o).unwrap().position = at;
}

/// The use's start choosing `target` (none for the ground) for `c` (`UseAbilityStart` 0x00743F50 at 0x007441F8).
pub(super) fn target_chosen(w: &mut World, c: u32, target: Option<u32>) {
    crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
        .combat
        .ability_target_chosen(c, target);
}

// ---------------------------------------------------------------------------------------------------------------------
// From the cast requirements.

/// `c`'s progress bar record (the conjure's), as the interface reads it.
pub(super) fn progress(w: &World, c: u32) -> crate::game::cast::SubActionProgress {
    *w.progress(c).unwrap()
}

/// `c`'s progress bar record left as `progress`, as an earlier use left it.
pub(super) fn with_progress(w: &mut World, c: u32, progress: crate::game::cast::SubActionProgress) {
    *w.progress_mut(c).unwrap() = progress;
}

/// The kind of `c`'s command under way.
pub(super) fn current_kind(w: &World, c: u32) -> Option<i32> {
    w.orders(c).unwrap().current.as_ref().map(|command| command.kind)
}

/// `c`'s cast record as CAST_START's SetAbilityResult leaves it.
pub(super) fn with_cast_record(w: &mut World, c: u32, record: crate::game::combat::CastRecord) {
    crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).cast = record;
}

/// The ABILITY_CAST_IMPACTs queued, in order, taken: (to whom, the event).
pub(super) fn impacts_queued(w: &mut World) -> Vec<(u32, EventData)> {
    std::iter::from_fn(|| w.next_due_to())
        .filter(|(_, q)| q.event.kind == ABILITY_CAST_IMPACT)
        .map(|(to, q)| (to, q.event))
        .collect()
}

/// The script `name` answering any event with `SetCommandResult(OBJECT_SELF, result)`.
pub(super) fn answering(name: &str, result: i32) -> Arc<Script> {
    script(
        name,
        vec![
            Op::Const(I(result)),
            Op::SelfObject,
            Op::Action {
                command: SET_COMMAND_RESULT,
                args: 2,
            },
        ],
    )
}

// ---------------------------------------------------------------------------------------------------------------------
// From the conjure requirements.

/// `ability_core` as a recorder: object 0 of the event it runs on kept on OBJECT_SELF as the local "o0".
pub(super) fn ability_core_keeping_object_0() -> Scripts {
    let ops = vec![
        Op::Const(I(0)),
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
    ];
    Scripts::default().with(script(crate::game::combat::ability::ABILITY_CORE, ops))
}

/// Whether `c` lists its effect `id`, valid.
pub(super) fn effect_listed(w: &World, c: u32, id: i32) -> bool {
    w.effects(c).unwrap().iter().any(|e| e.id == id && !e.invalid)
}

/// `c`'s effect `id` with its engine int 2 `engine_row` and script int 0 `script_int0`, as the visual's start writes
/// the first and a script the second.
pub(super) fn with_effect_ints(w: &mut World, c: u32, id: i32, engine_row: i32, script_int0: i32) {
    for e in w.effects_mut(c).unwrap().iter_mut().filter(|e| e.id == id) {
        e.engine.set_int(2, engine_row);
        if e.script.ints().is_empty() {
            e.script.push_int(0);
        }
        e.script.set_int(0, script_int0);
    }
}

// From the gate requirements' fixtures.

/// A spell (type 2, hostile or ground, Range 1, a conjure of anim row 40 and its visual 12), an item ability (type 4),
/// a talent asking melee and shield, one asking shield and two-handed, one asking ranged, dual, the appearance group,
/// the class or the mode, one costing 50 and a plain talent; apr_base appearances 5 (`DefaultEffectFlags` 1), 6 (2) and
/// 7 (group 2); bitm_base 2 a sword (Type 2), 3 a shield, 5 a staff, 6 a bow, 7 a two-handed sword (`EquippableSlots`
/// 1).
pub(super) const USE_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (1, "AbilityType", USE_SPELL, 2),
        (1, "AbilityType", ITEM_ABILITY, 4),
        (1, "AbilityType", 30, 1),
        (1, "AbilityType", 31, 1),
        (1, "AbilityType", 32, 1),
        (1, "AbilityType", 33, 1),
        (1, "AbilityType", 34, 1),
        (1, "AbilityType", 35, 1),
        (1, "AbilityType", 36, 1),
        (1, "AbilityType", 37, 1),
        (1, "AbilityType", 38, 1),
        (1, "AbilityType", PLAIN, 1),
        (1, "TargetType", USE_SPELL, 0x24),
        (1, "TargetType", ITEM_ABILITY, 0x24),
        (1, "TargetType", 30, 4),
        (1, "TargetType", 31, 4),
        (1, "TargetType", 32, 4),
        (1, "TargetType", 33, 4),
        (1, "TargetType", 34, 4),
        (1, "TargetType", 35, 4),
        (1, "TargetType", 36, 4),
        (1, "TargetType", 37, 4),
        (1, "TargetType", 38, 4),
        (1, "Range", USE_SPELL, 1),
        (1, "Range", crate::test_support::ANY, 0),
        (1, "ConjureAnim", USE_SPELL, 40),
        (1, "ConjureVFX", USE_SPELL, 12),
        (1, "Conditions", MELEE_SHIELD, 0x1 | 0x2),
        (1, "Conditions", SHIELD_TWO_HANDED, 0x2 | 0x80),
        (1, "Conditions", RANGED, 0x4),
        (1, "Conditions", DUAL, 0x40),
        (1, "Conditions", GROUP, 0x100),
        (1, "Condition_AppGroup", GROUP, 2),
        (1, "Conditions", WARRIOR_ONLY, 0x800),
        (1, "Conditions", NEEDS_MODE, 0x10),
        (1, "Condition_Mode", NEEDS_MODE, SUSTAINED),
        (2, "DefaultEffectFlags", 5, 1),
        (2, "DefaultEffectFlags", 6, 2),
        (2, "AppearanceRestrictionGroup", 7, 2),
        (3, "BUsesMana", 2, 1),
        (6, "Type", 2, 2),
        (6, "Type", 7, 2),
        (6, "Type", 3, 3),
        (6, "Type", 5, 5),
        (6, "Type", 6, 6),
        (6, "EquippableSlots", 7, 1),
    ],
    floats: &[(1, "Cost", COSTLY, 50.0), (1, "Cost", COSTS_FIVE, 5.0)],
    ..crate::test_support::Tables::NONE
};

pub(super) const USE_SPELL: i32 = 10;

pub(super) const ITEM_ABILITY: i32 = 20;

pub(super) const MELEE_SHIELD: i32 = 30;

/// [`USE_ROWS`] as the tables a test hands the game.
pub(super) fn use_rows() -> TableRows {
    TableRows::default().with(&USE_ROWS)
}

/// A creature in `area`, alive (health 10).
pub(super) fn living(w: &mut World, area: u32) -> u32 {
    let c = crate::test_support::creature(w, area, 0, Vec3::ZERO);
    crate::test_support::set_health(w, c, 10.0);
    c
}

/// The level's sight rays: clear only for a ray that ignores `ignore` and ends at `end`.
pub(super) struct SightOf {
    pub(super) ignore: u32,
    pub(super) end: Vec3,
}

impl Data for SightOf {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn attack_line_of_sight(&self, _: Vec3, _: Vec3, ignore: u32, end: Vec3, _: u32) -> Option<bool> {
        Some(ignore == self.ignore && end == self.end)
    }
}

/// An item of `base` with `ability`, tagged `tag`, owned by `owner`, worn in `slot` where one is given.
pub(super) fn owned_item(w: &mut World, owner: u32, base: i32, ability: i32, tag: &str, slot: Option<i32>) -> u32 {
    let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: base,
        stack: 1,
        ..Default::default()
    });
    data.ability = ability;
    data.owner = owner;
    w.get_mut(i).unwrap().item = Some(data);
    if let Some(slot) = slot {
        in_slot(w, owner, slot, i);
    }
    i
}

/// A valid effect on `o` whose flags are `flags`.
pub(super) fn flags(w: &mut World, o: u32, flags: i32) {
    flagged(w, o, flags, false);
}

// From the cast requirements' fixtures.

/// [`run_use`] in `w` with no tables and `scripts` loaded.
pub(super) fn step_use(
    w: &mut World,
    scripts: Option<&mut Scripts>,
    state: Casting,
    host: &mut Recorded,
    caster: u32,
) -> (Option<Casting>, Option<Launched>) {
    rule_on(w, None, scripts, |f| run_use(state, f, host, caster))
}

/// A caster with a use of ability 1 at a target a metre off under way, and the use's state in `phase`.
pub(super) fn casting(world: &mut World, phase: CastPhase) -> (u32, u32, Casting) {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let caster = world.add(ObjectType::Creature, "caster", "", area, Vec3::ZERO);
    let target = world.add(ObjectType::Creature, "target", "", area, Vec3::X);
    world.add_command(
        caster,
        CommandData {
            kind: USE_ABILITY,
            ints: vec![1],
            objects: vec![target],
            ..CommandData::default()
        },
    );
    world.start_next(caster, &crate::game::NoTables);
    let command = world.orders(caster).unwrap().current.as_ref().unwrap().id;
    let state = Casting {
        command,
        ability: 1,
        target,
        point: Vec3::ZERO,
        seen: Vec3::ZERO,
        vector: Vec3::ZERO,
        item: OBJECT_INVALID,
        row: AbilityRow::default(),
        reach: Some(1.0),
        melee: false,
        loop_anim: None,
        flight: None,
        stance: None,
        moves: UseMoves {
            approach: false,
            turn: false,
        },
        conjure: 0.0,
        conjure_effect: 0,
        conjure_speed: 1.0,
        walked_off: false,
        turning: false,
        approach_begun: false,
        turn_begun: false,
        aim_fire: false,
        approach: Approach::default(),
        phase,
        load: None,
        loaded: None,
        away: 0.0,
    };
    (caster, target, state)
}

/// Fixture: a ConjureAnim row, its start clip 1.2 s long.
pub(super) const CONJURE_ANIM: i32 = 40;

pub(super) const CONJURE_CLIP: f32 = 1.2;

/// [`first_conjure_answered`] with the caster's script allowing the use.
pub(super) fn first_conjure(
    conjure_anim: i32,
    seconds: f32,
    speed: f32,
    prepare: impl FnOnce(&mut World, u32, &mut Casting),
) -> (Option<Casting>, Recorded, World, u32) {
    first_conjure_answered(RESULT_SUCCESS, conjure_anim, seconds, speed, prepare)
}

/// Whether the host was told the use ended with `status` (the use's `end`).
pub(super) fn ended_with(host: &Recorded, status: i32) -> bool {
    host.lines
        .iter()
        .any(|l| l.ends_with(&format!("ends ability 1: {status}")))
}

// From the pending requirements' fixtures.

/// SetCommandResult(OBJECT_SELF, result) (716).
pub(super) fn answer(result: i32) -> Vec<Op> {
    vec![
        Op::Const(I(result)),
        Op::SelfObject,
        Op::Action {
            command: SET_COMMAND_RESULT,
            args: 2,
        },
    ]
}

/// A script named `name` keeping the event it runs on as its local "e" (SetLocalEvent 85 over GetCurrentEvent 108),
/// then `tail`.
pub(super) fn keeper(name: &str, tail: Vec<Op>) -> Arc<Script> {
    let mut ops = vec![
        Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        },
        Op::Const(Value::String("e".into())),
        Op::SelfObject,
        Op::Action {
            command: SET_LOCAL_EVENT,
            args: 3,
        },
    ];
    ops.extend(tail);
    script(name, ops)
}

// From the items requirements' fixtures.

/// A health poultice's ability: any item ability's row will do.
pub(super) const POULTICE: i32 = 300_001;

/// An item ability's row: type 4, targets itself or a friend, no range, and a cost that would stop a creature with
/// no mana were it charged (an item's is the item). Every item ability's `Cost` is 0 in abi_base; CanUseAbility asks
/// the cost of every type (0x0071CE90).
pub(super) const ITEM_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (abi_base::ID, "AbilityType", POULTICE, ITEM_TYPE),
        (abi_base::ID, "TargetType", POULTICE, TARGET_SELF | TARGET_FRIENDLY),
        (abi_base::ID, "Range", POULTICE, 0),
    ],
    floats: &[(abi_base::ID, "Cost", POULTICE, 0.0)],
    ..crate::test_support::Tables::NONE
};

/// A creature outside the party with `stack` poultices in its backpack (an item tagged [`POULTICE_TAG`]) and the
/// poultice's ability in its own list (`HasAbilitySource` 0x0071C0A0 outside the pool): the world, the creature, the
/// item.
pub(super) fn poultice_scene(stack: i32) -> (World, u32, u32) {
    let (mut w, area) = world();
    let hero = creature(&mut w, area);
    let item = w.add(ObjectType::Item, POULTICE_TAG, "poultice", OBJECT_INVALID, Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: 1,
        stack,
        ..Default::default()
    });
    data.ability = POULTICE;
    data.owner = hero;
    data.droppable = true;
    w.get_mut(item).unwrap().item = Some(data);
    w.holdings_mut(hero).unwrap().inventory.push(item);
    listed(&mut w, hero, AbilityType::Talent, POULTICE);
    (w, hero, item)
}

// From the cast requirements' fixtures.

/// A use of a ranged ability approaching its target, out of its reach of half a metre (`dead` sets the target's
/// health to 0), run one frame: whether it goes on, and what it asked of its host.
pub(super) fn ranged_approach(row: AbilityRow, reach: f32, dead: bool, blind: bool) -> (bool, Vec<&'static str>) {
    let mut world = World::default();
    let (caster, target, mut state) = casting(&mut world, CastPhase::Approach);
    crate::test_support::set_health(&mut world, caster, 10.0);
    crate::test_support::set_health(&mut world, target, if dead { 0.0 } else { 10.0 });
    state.row = row;
    state.reach = Some(reach);
    state.moves.approach = true;
    let mut host = Recorded {
        blind,
        ..Recorded::default()
    };
    let (left, _) = step_use(&mut world, None, state, &mut host, caster);
    (left.is_some(), host.asked)
}

// From the gate requirements' fixtures.

pub(super) const SHIELD_TWO_HANDED: i32 = 31;

pub(super) const RANGED: i32 = 32;

pub(super) const DUAL: i32 = 33;

pub(super) const GROUP: i32 = 34;

pub(super) const WARRIOR_ONLY: i32 = 35;

pub(super) const NEEDS_MODE: i32 = 36;

pub(super) const COSTLY: i32 = 37;

pub(super) const SUSTAINED: i32 = 38;

/// An ability with no type or conditions in the rows, costing 5.
pub(super) const COSTS_FIVE: i32 = 39;

/// A talent with no cost and no conditions.
pub(super) const PLAIN: i32 = 41;

// From the items requirements' fixtures.

/// The poultice's tag.
pub(super) const POULTICE_TAG: &str = "gen_im_cns_pot_hlt_01";

// From the cast requirements' fixtures.

/// The use's steps run for one of its owner's steps, from where `state`'s phase and flags say it is, in the order the
/// start and the pending step add them (`UseAbility::started`, `UseAbility::queued_by_pending`): the approach unless
/// the use moves not or its turn has begun, the turn, the pending step, the conjure, the use; each done hands on to
/// the next in the same step. A failure ends the command, as the runner does. The state while the use goes on (its
/// last step done too: finished, the command waiting for its next step's head), and the projectile launched.
pub(super) fn run_use(
    mut state: Casting,
    f: &mut Functions<'_>,
    host: &mut Recorded,
    caster: u32,
) -> (Option<Casting>, Option<Launched>) {
    let mut length_ms = 0;
    let mut launched = None;
    let answer = (|| {
        match state.phase {
            CastPhase::Approach => {
                if state.moves.approach && !state.turning && !state.turn_begun {
                    let answer = state.approach_run(&mut f.game, host, caster);
                    if answer != Answer::Done {
                        return answer;
                    }
                }
                if state.moves.turn {
                    let answer = state.turn_run(&mut f.game, host, caster);
                    if answer != Answer::Done {
                        return answer;
                    }
                }
                if state.row.conjure_unread {
                    return Answer::Done;
                }
                let answer = state.pending_run(&mut f.game, host, caster);
                if answer != Answer::Done {
                    return answer;
                }
                let answer = state.conjure_run(f.game.world, f.game.tables(), host, caster, &mut length_ms);
                if answer != Answer::Done {
                    return answer;
                }
            }
            CastPhase::Conjure { .. } => {
                let answer = state.conjure_run(f.game.world, f.game.tables(), host, caster, &mut length_ms);
                if answer != Answer::Done {
                    return answer;
                }
            }
            _ => {}
        }
        let (answer, projectile) = state.cast_run(&mut f.game, host, caster);
        launched = projectile;
        answer
    })();
    match answer {
        Answer::Failed(status) => {
            f.game.world.complete(caster, status);
            (None, launched)
        }
        Answer::Done if state.row.conjure_unread && matches!(state.phase, CastPhase::Approach) => {
            f.game.world.complete(caster, SUCCESSFUL);
            (None, launched)
        }
        _ => (Some(state), launched),
    }
}

/// A use of a spell (AbilityType 2) whose approach and turn are done, its caster's script answering COMMAND_PENDING
/// with `answer`, its row's ConjureAnim `conjure_anim`, its conjure `seconds` long at `speed`: the run of its pending
/// step and the first of its conjure (sub-action 7, `CSSubActionHandler::Conjure` 0x007A66A0). What is left of the
/// use, its host, the world and the caster.
pub(super) fn first_conjure_answered(
    answer: i32,
    conjure_anim: i32,
    seconds: f32,
    speed: f32,
    prepare: impl FnOnce(&mut World, u32, &mut Casting),
) -> (Option<Casting>, Recorded, World, u32) {
    let mut world = World::default();
    let (caster, _, mut state) = casting(&mut world, CastPhase::Approach);
    with_script(&mut world, caster, CASTER_SCRIPT);
    state.row.ability_type = 2;
    state.row.conjure_anim = conjure_anim;
    state.conjure = seconds;
    state.conjure_speed = speed;
    prepare(&mut world, caster, &mut state);
    let mut host = Recorded {
        now: 3.0,
        clips: [(CONJURE_ANIM, CONJURE_CLIP)].into_iter().collect(),
        ..Recorded::default()
    };
    let mut scripts = Scripts::default().with(answering(CASTER_SCRIPT, answer));
    let (left, _) = step_use(&mut world, Some(&mut scripts), state, &mut host, caster);
    (left, host, world, caster)
}

// From the cast requirements' fixtures.

/// Fixture: the name of the caster's script.
pub(super) const CASTER_SCRIPT: &str = "caster_core";
