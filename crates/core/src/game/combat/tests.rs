//! Tests of a creature in a fight, a file to a concern: the helpers they share, and [`item`], the loot the crate's
//! other tests give a creature.

mod appearance;
mod bags;
mod creature_script;
mod death;
mod health;
mod hostility;
mod mana;
mod perceived;
mod property_writes;
mod weapons;

use super::body_bag::BODY_BAG;
use super::script_commands::WEAPON_DEFAULT;
use crate::scripting::commands::names::{
    CAN_USE_CONDITIONED_ABILITY, CLEAR_CREATURE_PROPERTIES, CLEAR_PERCEPTION_LIST,
    DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, DEPRECATED_GET_MAX_HEALTH, GET_ACTIVE_WEAPON_SET, GET_APPEARANCE_TYPE,
    GET_CAN_DIE_PERMANENTLY, GET_CREATURE_ATTRIBUTE, GET_CREATURE_BODY_BAG, GET_CREATURE_GENDER,
    GET_CREATURE_GORE_LEVEL, GET_CREATURE_MANA, GET_CREATURE_MAX_MANA, GET_CREATURE_MAX_STAMINA, GET_CREATURE_PROPERTY,
    GET_CREATURE_RACIAL_TYPE, GET_CREATURE_STAMINA, GET_HEALTH, GET_PERCEIVED_CREATURE_LIST,
    GET_WEAPON_ARMOR_PENETRATION, GET_WEAPON_ATTACK_RATING, GET_WEAPON_BASE_DAMAGE, GET_WEAPON_STRENGTH_MODIFIER,
    GET_WEAPON_STYLE, HAS_DEATH_EFFECT, IS_DEAD, IS_MOVING, IS_PARTY_PERCEIVING_HOSTILES, IS_PERCEIVING,
    IS_PERCEIVING_HOSTILES, IS_PLOT, PLAY_ADDITIVE_ANIMATION, PRINT_INTEGER, SET_ABILITY_RESULT, SET_APPEARANCE_TYPE,
    SET_CREATURE_GENDER, SET_CREATURE_GORE_LEVEL, SET_CREATURE_MANA, SET_CREATURE_MAX_MANA, SET_CREATURE_MAX_STAMINA,
    SET_CREATURE_PROPERTY, SET_CREATURE_RACIAL_TYPE, SET_CREATURE_STAMINA, SET_DEAD, SET_MAX_HEALTH, SET_NUM_TACTICS,
    SET_REACTION_OVERRIDE, SPAWN_BODY_BAG, SWITCH_WEAPON_SET, TRIGGER_PERCEPTION, UPDATE_CREATURE_PROPERTY,
};
use std::sync::Arc;

use super::*;
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::{OBJECT_INVALID, OBJECTS, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;

use crate::test_support::call;
use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL};

/// Runs `command` as a script's ACTION does, as `caller` with `tables` at hand: its first `args` cells the arguments
/// (the first on top), the rest left beneath them. The stack it leaves, or why the script stopped.
fn run(
    world: &mut World,
    caller: u32,
    tables: Option<&dyn crate::world::game::Data>,
    command: u16,
    cells: &[Value],
    args: u8,
) -> Result<Vec<Value>, crate::scripting::machine::Error> {
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = tables;
    machine.run(&script, &mut f)?;
    Ok(machine.stack().to_vec())
}

/// `life::set_property` (`CCCreatureStats`' setters with the script's flag 1): `o`'s property `p`, its `kind` made
/// `value`.
fn set_property(w: &mut World, o: u32, p: i32, kind: crate::world::properties::PropertyValue, value: f32) {
    life::set_property(&mut crate::scripting::delivery::functions(w).game, o, p, kind, value);
}

fn creature(world: &mut World) -> u32 {
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    // The hero in the same area: a creature in no AI level list is not updated (creature_update.rs).
    let hero = world.hero();
    world.put_in_area(hero, area);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    // The player's group, as a template gives it (a creature with none has -1).
    world.standing_mut(c).unwrap().allegiance.group = 0;
    c
}

use Value::{Float as F, Int as I, Object as O};

pub(crate) fn item(world: &mut World, holder: u32, droppable: bool) -> u32 {
    let area = world.place(holder).unwrap().area;
    let id = world.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    world.insert_part(
        id,
        crate::game::items::ItemData {
            base_item: 1,
            variation: 0,
            material: 0,
            material_progress: 0,
            stack: 1,
            owner: holder,
            droppable,
            stealable: false,
            indestructible: false,
            irremovable: false,
            plot: false,
            unique: false,
            damaged: false,
            made: false,
            no_template: false,
            heraldry: 0,
            newly_acquired: false,
            value: 0,
            base_cost: 0,
            sub_group: 0,
            store_mark: crate::game::store::StoreMark::Unmarked,
            ability: 0,
            props: Default::default(),
            runes: Vec::new(),
            reservations: Vec::new(),
            property_vfx: Default::default(),
        },
    );
    world.holdings_mut(holder).unwrap().inventory.push(id);
    id
}

/// A world whose properties.gda rows hold Mana/Stamina (8) as a depletable, Min 0 and Max 999, or none where
/// `with_mana` is false (another row stands in, so the table is read); and a creature in it with property 8's base 30.
fn mana_world(with_mana: bool) -> (World, u32) {
    use crate::world::properties::definitions::Row;
    use crate::world::properties::definitions::Rows;
    use crate::world::properties::property::Kind;
    let row = |kind| Row {
        kind,
        min: 0.0,
        max: 999.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    let mut rows = Rows::new();
    rows.insert(1, row(Kind::Attribute));
    if with_mana {
        rows.insert(MANA_STAMINA, row(Kind::Depletable));
    }
    let mut w = World::default();
    w.set_property_rows(rows);
    let c = creature(&mut w);
    life::set_property(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        MANA_STAMINA,
        crate::world::properties::BASE,
        30.0,
    );
    (w, c)
}

/// The MANA_STAM_DEPLETED events queued for `c` since the last call, by their creators (the queue is taken).
fn depleted_creators(w: &mut World, c: u32) -> Vec<u32> {
    w.take_due_for_test()
        .into_iter()
        .filter(|(to, e)| *to == c && e.kind == life::MANA_STAM_DEPLETED)
        .map(|(_, e)| e.creator)
        .collect()
}

/// The death-duration effects `o` holds.
fn death_effects(w: &World, o: u32) -> usize {
    w.effects(o)
        .unwrap()
        .iter()
        .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH && !e.invalid)
        .count()
}

/// Fixture: an attribute that is neither health nor mana or stamina.
const SET_MODIFIER_OTHER: i32 = 1;

/// A world whose properties.gda rows hold health (7) and mana or stamina (8) as depletables from 0, and an attribute
/// (`SET_MODIFIER_OTHER`), each from 0 to 999; and a creature in it with health 50 of 50 and mana 30 of 30. The queue
/// is left empty.
fn set_modifier_world() -> (World, u32) {
    use crate::world::properties::definitions::Row;
    use crate::world::properties::definitions::Rows;
    use crate::world::properties::property::Kind;
    use crate::world::properties::{BASE, CURRENT};
    let row = |kind| Row {
        kind,
        min: 0.0,
        max: 999.0,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    let mut rows = Rows::new();
    rows.insert(SET_MODIFIER_OTHER, row(Kind::Attribute));
    rows.insert(HEALTH, row(Kind::Depletable));
    rows.insert(MANA_STAMINA, row(Kind::Depletable));
    let mut w = World::default();
    w.set_property_rows(rows);
    let c = creature(&mut w);
    let mut f = crate::scripting::delivery::functions(&mut w);
    life::set_property(&mut f.game, c, HEALTH, BASE, 50.0);
    life::set_property(&mut f.game, c, HEALTH, CURRENT, 50.0);
    life::set_property(&mut f.game, c, MANA_STAMINA, BASE, 30.0);
    life::set_property(&mut f.game, c, MANA_STAMINA, CURRENT, 30.0);
    depleted_creators(&mut w, c);
    (w, c)
}

/// A writer of a creature's property, as the stats' callers write one.
#[derive(Clone, Copy, Debug)]
enum Write {
    /// `CCCreatureStats::SetModifier` 0x0071B280, `SetCreatureProperty`'s modifier with its flag 1 (0x00669982).
    SetModifier,
    /// `CCCreatureStats::AddModifier` 0x0071B2D0 with the caller's flag: 1 from `UpdateCreatureProperty` (0x00669A61)
    /// and from the passives (`ApplyPassive`, 0x0071B82F) and an item's stats (`ApplyItemStats`, 0x0071B582), 0 from
    /// the engine's effects.
    AddModifier(bool),
    /// `CCCreatureStats::AddToCurrent` 0x0071B370 with the caller's flag: 1 from `UpdateCreatureProperty` (0x00669A87).
    AddToCurrent(bool),
    /// `CCCreature::SetCurrentHealth` (0x006A7DD0) as Paragon runs it: `CCCreatureStats::SetCurrent(7, value, flag)`
    /// (0x006A7DEF `PUSH 0x7`, 0x006A7DFA), `life::set_property` of the current with its flag 1.
    SetCurrent,
    /// `UpdateCreatureProperty` (0x006699C0) of the value kind given, its four arguments popped in order: object,
    /// property, delta, kind (0x006699CE to 0x00669A1C).
    Update(crate::world::properties::PropertyValue),
}

/// `o`'s property `p` written by `how` with `value`.
fn write(w: &mut World, o: u32, p: i32, how: Write, value: f32) {
    let (kind, flag) = match how {
        Write::SetModifier => return set_property(w, o, p, MODIFIER, value),
        Write::SetCurrent => return set_property(w, o, p, CURRENT, value),
        Write::Update(kind) => {
            call(
                w,
                o,
                UPDATE_CREATURE_PROPERTY,
                &[O(o), I(p), F(value), I(kind.number())],
            );
            return;
        }
        Write::AddModifier(flag) => (MODIFIER, flag),
        Write::AddToCurrent(flag) => (CURRENT, flag),
    };
    life::update_property_flagged(
        &mut crate::scripting::delivery::functions(w).game,
        o,
        p,
        kind,
        value,
        flag,
    );
}

fn current(w: &mut World, o: u32, p: i32) -> f32 {
    life::property(w, &crate::game::NoTables, o, p, crate::world::properties::CURRENT).unwrap()
}
