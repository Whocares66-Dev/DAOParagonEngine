//! Fixtures the creature's tests share.

use crate::game::combat::tests::call;
use crate::math::Vec3;
use crate::scripting::value::Value;
use crate::scripting::value::Value::Int as I;
use crate::scripting::value::Value::Object as O;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// abi_base (table 1) and guitypes (table 111) for `AddAbility`: 10 a talent and 11 a spell, both of GUIType 5, whose
/// BlendTree is "tree_a", 11 named by string 777 with the icon "ico_11"; 12 of AbilityType 0; 13 an item's ability
/// (type 4); 14 a talent of GUIType [`super::GUI_TYPE_HIDDEN`]; 100051 to 100054 the Survival ranks, skills. Any other ability
/// has no row.
pub(crate) struct AddRows;

impl crate::world::game::Data for AddRows {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        if table != 1 {
            return None;
        }
        match (row, column) {
            (10, "AbilityType") => Some(1),
            (11, "AbilityType") => Some(2),
            (12, "AbilityType") => Some(0),
            (13, "AbilityType") => Some(crate::game::abilities::held::ITEM),
            (14, "AbilityType") => Some(1),
            (100_051..=100_054, "AbilityType") => Some(3),
            (10 | 11, "GUIType") => Some(5),
            (14, "GUIType") => Some(super::GUI_TYPE_HIDDEN),
            (11, "NameStrRef") => Some(777),
            _ => None,
        }
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        match (table, column, row) {
            (111, "BlendTree", 5) => Some("tree_a".to_owned()),
            (1, "Icon", 11) => Some("ico_11".to_owned()),
            _ => None,
        }
    }
}

/// The script's AddAbility (253, the native 0x00669AB0 calling `AddAbility` 0x0071EAC0 at 0x00669BCB) of `ability` on
/// `o`, no banner asked, with [`AddRows`].
pub(crate) fn add(w: &mut World, o: u32, ability: i32) {
    use crate::scripting::machine::{Machine, Op, Script};
    let ops = vec![
        Op::Const(I(0)),
        Op::Const(I(ability)),
        Op::Const(O(o)),
        Op::Action {
            command: crate::scripting::commands::names::ADD_ABILITY,
            args: 3,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("t", ops));
    let mut f = crate::scripting::commands::Functions::new(w);
    f.data = Some(&AddRows);
    Machine::default().run(&script, &mut f).unwrap();
}

/// One of the abilities' script commands (HasAbility 252, AddAbility 253, RemoveAbility 254: the native 0x00669AB0)
/// run with `args` and [`AddRows`]; what it left on the stack, or its failure.
pub(crate) fn ability_command(w: &mut World, command: u16, args: &[Value]) -> Result<Vec<Value>, String> {
    use crate::scripting::machine::{Machine, Op, Script};
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("t", ops));
    let mut machine = Machine::default();
    machine.caller = w.hero();
    let mut f = crate::scripting::commands::Functions::new(w);
    f.data = Some(&AddRows);
    machine.run(&script, &mut f).map_err(|e| format!("{e:?}"))?;
    Ok(machine.stack().to_vec())
}

/// HasAbility (252) of `ability` on `o`, the one int it pushes.
pub(crate) fn has(w: &mut World, o: u32, ability: i32) -> Vec<Value> {
    ability_command(w, crate::scripting::commands::names::HAS_ABILITY, &[O(o), I(ability)]).unwrap()
}

/// A creature outside the party, in the hero's area.
pub(crate) fn stranger(w: &mut World) -> u32 {
    w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO)
}

pub(crate) fn held(w: &World, o: u32) -> Vec<i32> {
    w.get(o).unwrap().abilities.iter().copied().collect()
}

/// The trees `o` asked applied or removed, in order.
pub(crate) fn tree_orders(w: &World, o: u32) -> Vec<crate::world::properties::TreeOrder> {
    w.get(o).unwrap().creature.tree_orders.clone()
}

/// Fixture: script.ldf's GROUP_PC, the player's group.
pub(crate) const GROUP_PC: i32 = 0;
/// Fixture: script.ldf's GROUP_HOSTILE.
pub(crate) const GROUP_HOSTILE: i32 = 1;

/// SetGroupHostility as a script calls it: groups `a` and `b` made hostile (1) or not (0).
pub(crate) fn set_group_hostility(w: &mut World, a: i32, b: i32, value: i32) {
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    call(
        w,
        c,
        crate::scripting::commands::names::SET_GROUP_HOSTILITY,
        &[I(a), I(b), I(value)],
    );
}

/// A command of the given type, for a creature's list.
pub(crate) fn command(kind: i32) -> crate::game::commands::CommandData {
    crate::game::commands::CommandData {
        kind,
        ..Default::default()
    }
}

/// A creature in an area with Health's base 50 (so its total is 50) and its current 30.
pub(crate) fn health_thirty_of_fifty(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let mut f = crate::scripting::commands::Functions::new(w);
    f.set_property(c, crate::game::combat::HEALTH, crate::world::properties::BASE, 50.0);
    f.set_property(c, crate::game::combat::HEALTH, crate::world::properties::CURRENT, 30.0);
    c
}

/// Sets the creature's Health current as `SetCreatureProperty` does, and reads it back.
pub(crate) fn set_health_current(w: &mut World, c: u32, value: f32) -> f32 {
    crate::scripting::commands::Functions::new(w).set_property(
        c,
        crate::game::combat::HEALTH,
        crate::world::properties::CURRENT,
        value,
    );
    crate::world::properties::property_current(w, c, crate::game::combat::HEALTH)
}

pub(crate) fn current(w: &World, c: u32, property: i32) -> f32 {
    crate::world::properties::property_current(w, c, property)
}

/// A creature holding `ranks` as its class list (+0x544), as a save loads it.
pub(crate) fn creature_with_ranks(w: &mut World, ranks: &[(i32, i32)]) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    w.get_mut(c).unwrap().creature.class_ranks = ranks.to_vec();
    c
}

/// The creature's class list as it stands.
pub(crate) fn ranks_of(w: &World, c: u32) -> Vec<(i32, i32)> {
    w.get(c).unwrap().creature.class_ranks.clone()
}

/// ShowAsAllyOnMap (0x006665C0) on `o` with `v`, run by the hero.
pub(crate) fn show_as_ally_on_map(w: &mut World, o: u32, v: i32) -> Vec<Value> {
    let hero = w.hero();
    call(
        w,
        hero,
        crate::scripting::commands::names::SHOW_AS_ALLY_ON_MAP,
        &[O(o), I(v)],
    )
}

/// An item of no base, held by `holder` in its own list (not the party's pack).
pub(crate) fn held_item(w: &mut World, holder: u32) -> u32 {
    let item = w.add(
        ObjectType::Item,
        "i",
        "i",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    let mut data = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate::default());
    data.owner = holder;
    w.get_mut(item).unwrap().item = Some(data);
    w.get_mut(holder).unwrap().inventory.push(item);
    item
}

/// An item of no base held by nothing, added to `to`; answers it and who was told INVENTORY_ADDED of it (queued: no 0x400).
pub(crate) fn told_of_add(w: &mut World, to: u32) -> (u32, Vec<u32>) {
    let item = w.add(
        ObjectType::Item,
        "i",
        "i",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    w.get_mut(item).unwrap().item = Some(crate::game::items::ItemData::of(
        &crate::game::items::ItemTemplate::default(),
    ));
    crate::scripting::commands::Functions::new(w).add_item(item, to);
    let told = w
        .pending_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == crate::game::items::EVENT_INVENTORY_ADDED && q.event.objects == [item])
        .map(|(to, _)| to)
        .collect();
    (item, told)
}

/// A creature, its weapon-set record 0 (one weapon, drawn with the main hand), with one queued command that is not static.
pub(crate) fn loaded_creature() -> (World, u32) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    w.get_mut(c)
        .unwrap()
        .creature
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(0));
    w.add_command(
        c,
        crate::game::commands::CommandData {
            kind: crate::game::commands::SHEATHING,
            ..Default::default()
        },
    );
    (w, c)
}

/// `OnCreated` (0x006C2010) run on `c`, as a creature's load ends.
pub(crate) fn created(w: &mut World, c: u32) {
    crate::world::creature::model_loaded::on_created(&mut crate::scripting::commands::Functions::new(w), c);
}

/// A creature as `CCCreature::InitMembers` (0x006B4070) makes it, its combat data fresh from `CCCombatData::CCCombatData`
/// (0x007C37A0): nothing set on it.
pub(crate) fn made() -> (World, u32) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    (w, c)
}

pub(crate) fn creature(w: &mut World) -> u32 {
    w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO)
}
