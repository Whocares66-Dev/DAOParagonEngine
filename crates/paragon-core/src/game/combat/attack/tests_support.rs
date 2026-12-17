//! Fixtures the attack's tests share.

use crate::TABLE_APPEARANCE;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::combat::attack::swing::attack_pending;
use crate::game::combat::attack::turn_toward::PendingTurn;
use crate::game::combat::attack::turn_toward::attack_pending_turn;
use crate::game::combat::contract_support::{DURATION, set_duration, set_results};
use crate::game::commands::ATTACK;
use crate::game::commands::CommandData;
use crate::game::effects::EFFECT;
use crate::game::effects::EffectData;
use crate::game::items::ItemData;
use crate::game::items::ItemTemplate;
use crate::math::Vec3;
use crate::scripting::commands::names::EFFECT_IMPACT;
use crate::scripting::commands::names::GET_ATTACK_IMPACT_DAMAGE_EFFECT;
use crate::scripting::events::Scripts;
use crate::scripting::machine::Op;
use crate::scripting::machine::Script;
use crate::scripting::value::Engine;
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value;
use crate::test_support::creature;
use crate::test_support::set_health;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use std::collections::HashMap;
use std::sync::Arc;

pub(crate) struct Table(pub(crate) HashMap<String, Arc<Script>>);

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// apr_base's PerSpace: appearance 7 a giant spider's 0.7, every other a human's 0.35.
pub(crate) const APPEARANCES: crate::test_support::Tables = crate::test_support::Tables {
    floats: &[
        (TABLE_APPEARANCE, "PerSpace", 7, 0.7),
        (TABLE_APPEARANCE, "PerSpace", crate::test_support::ANY, 0.35),
    ],
    ..crate::test_support::Tables::NONE
};

/// EffectImpact(damage, OBJECT_INVALID, 0, 0, 0) pushed.
pub(crate) fn impact(damage: f32) -> Vec<Op> {
    vec![
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(0)),
        Op::Const(Value::Int(0)),
        Op::Const(Value::Object(OBJECT_INVALID)),
        Op::Const(Value::Float(damage)),
        Op::Action {
            command: EFFECT_IMPACT,
            args: 5,
        },
    ]
}

/// An attacker whose script answers COMMAND_PENDING with [`set_results`]`(result1, result2)` and
/// [`set_duration`]`(`[`DURATION`]`)`; and its target, a giant spider (appearance 7).
pub(crate) fn fight(result1: i32, result2: i32) -> (World, Table, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let attacker = world.add(ObjectType::Creature, "attacker", "attacker", area, Vec3::ZERO);
    let target = world.add(ObjectType::Creature, "target", "target", area, Vec3::new(2.0, 0.0, 0.0));
    world.script_state_mut(attacker).unwrap().script = "attacker_core".into();
    world.model_state_mut(target).unwrap().appearance = 7;
    // The attack command under way, as the host has it while it swings.
    world.add_command(
        attacker,
        CommandData {
            kind: ATTACK,
            ints: vec![0],
            objects: vec![target],
            ..CommandData::default()
        },
    );
    world.start_next(attacker, &crate::game::NoTables);
    let mut ops = set_results(result1, result2);
    ops.extend(set_duration(DURATION));
    ops.push(Op::Retn);
    let scripts = Table(HashMap::from([(
        "attacker_core".to_owned(),
        Arc::new(Script::assemble("attacker_core", ops)),
    )]));
    (world, scripts, attacker, target)
}

/// The swing's pending of `attacker` at `target` (`attack_pending`, melee).
pub(crate) fn pending(world: &mut World, scripts: &mut Table, attacker: u32, target: u32) -> Result<Swing, i32> {
    attack_pending_with(world, scripts, attacker, target, false)
}

/// The shot's pending of `attacker` at `target` (`attack_pending`, ranged).
pub(crate) fn shot(world: &mut World, scripts: &mut Table, attacker: u32, target: u32) -> Result<Swing, i32> {
    attack_pending_with(world, scripts, attacker, target, true)
}

fn attack_pending_with(
    world: &mut World,
    scripts: &mut Table,
    attacker: u32,
    target: u32,
    ranged: bool,
) -> Result<Swing, i32> {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.scripts = Some(scripts);
    attack_pending(&mut f.game, attacker, target, ranged)
}

pub(crate) fn swing_of(result: i32) -> Swing {
    Swing {
        hands: [
            Hand {
                result,
                target: 2,
                effect: 7,
            },
            Hand::default(),
        ],
        ..Swing::default()
    }
}

/// An impact effect of id `id`, told apart by its one float `mark`.
pub(crate) fn kept_effect(id: i32, mark: f32) -> EffectData {
    EffectData {
        id,
        kind: 1,
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            floats: vec![mark],
            ..crate::game::data_arrays::Lists::default()
        }),
        ..EffectData::default()
    }
}

/// GetAttackImpactDamageEffect(attacker, id): the effect it hands the script.
pub(crate) fn impact_effect(world: &mut World, attacker: u32, id: i32) -> EffectData {
    let stack = crate::test_support::call(
        world,
        attacker,
        GET_ATTACK_IMPACT_DAMAGE_EFFECT,
        &[Value::Object(attacker), Value::Int(id)],
    );
    let Value::Engine(Engine { kind: EFFECT, data: id }) = &stack[0] else {
        panic!("{stack:?}")
    };
    let Some(EngineData::Effect(e)) = id.as_deref() else {
        panic!("no effect")
    };
    e.clone()
}

/// The current event stored on OBJECT_SELF as locals: ints 0 and 1 as "i0" and "i1", objects 0 and 1 as "o0" and "o1",
/// the creator as "creator" and the type as "kind" (GetCurrentEvent 108, GetEventInteger 113, GetEventObject 117,
/// GetEventCreator 109, GetEventType 111, SetLocalInt 64, SetLocalObject 73); then `tail`.
pub(crate) fn pending_turn_recorder(tail: Vec<Op>) -> Arc<Script> {
    use crate::scripting::commands::names::{
        GET_CURRENT_EVENT, GET_EVENT_CREATOR, GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TYPE, SET_LOCAL_INT,
        SET_LOCAL_OBJECT,
    };
    let event = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let store = |ops: &mut Vec<Op>, name: &str, set: u16| {
        ops.push(Op::Const(Value::String(name.into())));
        ops.push(Op::SelfObject);
        ops.push(Op::Action { command: set, args: 3 });
    };
    let mut ops = Vec::new();
    for i in 0..2 {
        ops.push(Op::Const(Value::Int(i)));
        ops.push(event());
        ops.push(Op::Action {
            command: GET_EVENT_INTEGER,
            args: 2,
        });
        store(&mut ops, &format!("i{i}"), SET_LOCAL_INT);
        ops.push(Op::Const(Value::Int(i)));
        ops.push(event());
        ops.push(Op::Action {
            command: GET_EVENT_OBJECT,
            args: 2,
        });
        store(&mut ops, &format!("o{i}"), SET_LOCAL_OBJECT);
    }
    ops.push(event());
    ops.push(Op::Action {
        command: GET_EVENT_CREATOR,
        args: 1,
    });
    store(&mut ops, "creator", SET_LOCAL_OBJECT);
    ops.push(event());
    ops.push(Op::Action {
        command: GET_EVENT_TYPE,
        args: 1,
    });
    store(&mut ops, "kind", SET_LOCAL_INT);
    ops.extend(tail);
    ops.push(Op::Retn);
    Arc::new(Script::assemble("owner_core", ops))
}

/// SetCommandResult(OBJECT_SELF, result) (716).
pub(crate) fn command_result(result: i32) -> Vec<Op> {
    vec![
        Op::Const(Value::Int(result)),
        Op::SelfObject,
        Op::Action {
            command: crate::scripting::commands::names::SET_COMMAND_RESULT,
            args: 2,
        },
    ]
}

/// An owner creature at the origin with the orientation vector +y (its right +x), whose script records COMMAND_PENDING
/// and then runs `tail`, the names it keeps declared; a creature target at `at`.
pub(crate) fn turn_scene(at: Vec3, tail: Vec<Op>) -> (World, Table, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let owner = world.add(ObjectType::Creature, "owner", "owner", area, Vec3::ZERO);
    let target = world.add(ObjectType::Creature, "target", "target", area, at);
    world.place_mut(owner).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
    world.script_state_mut(owner).unwrap().script = "owner_core".into();
    crate::test_support::declare_recorded(&mut world, owner);
    world.orders_mut(owner).unwrap().command_result = 0;
    let scripts = Table(HashMap::from([("owner_core".to_owned(), pending_turn_recorder(tail))]));
    (world, scripts, owner, target)
}

pub(crate) fn turn(world: &mut World, scripts: &mut Table, owner: u32, target: u32) -> Result<PendingTurn, i32> {
    let mut f = crate::scripting::delivery::functions(world);
    f.game.scripts = Some(scripts);
    attack_pending_turn(&mut f.game, owner, target)
}

/// Whether COMMAND_PENDING ran on `o`'s script (the recorder stores the event's type, which no event has 0 for, over
/// the declared 0).
pub(crate) fn pending_ran(world: &World, o: u32) -> bool {
    world
        .script_state(o)
        .unwrap()
        .locals
        .ints
        .get("kind")
        .is_some_and(|kind| *kind != 0)
}

/// apr_base (2): appearance 1 a humanoid (`CombatModelTree` naming combat_humanoid), 2 a beast, 3 a humanoid of
/// `PerSpace` 0, 4 a humanoid whose `DefaultEffectFlags` are `flags`; bitm_base (6): base item 10 a bow (Type 6, Range
/// 45), 11 a bow with no Range, 12 a staff (5), 13 a sword (2).
pub(crate) struct Tables {
    pub(super) flags: i32,
}

impl Data for Tables {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (6, "Type", 10 | 11) => Some(6),
            (6, "Type", 12) => Some(5),
            (6, "Type", 13) => Some(2),
            (2, "DefaultEffectFlags", 4) => Some(self.flags),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (6, "Range", 10) => Some(45.0),
            (2, "PerSpace", 3) => Some(0.0),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 2 && column == "CombatModelTree")
            .then(|| if row == 2 { "combat_beast" } else { "combat_humanoid" }.into())
    }
}

pub(crate) const PLAIN: Tables = Tables { flags: 0 };

/// A creature of `appearance` holding an item of `base_item` in its main hand (none for none), alive.
pub(crate) fn armed(w: &mut World, area: u32, appearance: i32, base_item: Option<i32>) -> u32 {
    let c = creature(w, area, 0, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = appearance;
    set_health(w, c, 10.0);
    if let Some(base_item) = base_item {
        let item = weapon(w, base_item);
        w.holdings_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, item);
    }
    c
}

/// An item of `base_item`, one of a stack, held by no one.
pub(crate) fn weapon(w: &mut World, base_item: i32) -> u32 {
    let item = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    w.insert_part(
        item,
        ItemData::of(&ItemTemplate {
            base_item,
            stack: 1,
            ..Default::default()
        }),
    );
    item
}

/// `has_ranged_weapon` of `c` over `data`.
pub(crate) fn ranged(w: &mut World, data: Option<&dyn Data>, c: u32) -> bool {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    crate::game::items::equipment::has_ranged_weapon(f.game.world, f.game.tables, c)
}

/// For `Commands::AttackStart`: apr_base (2) every row a humanoid, `PerSpace` 0.35 for row 1, 0.45 for row 5, 0.25 for
/// row 6; bitm_base (6) base item 10 a bow (Type 6) of Range `range`, 11 a bow with no Range, 13 a sword (Type 2).
pub(crate) struct Kit {
    pub(super) range: f32,
}

impl Data for Kit {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (6, "Type", 10 | 11) => Some(6),
            (6, "Type", 13) => Some(2),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (6, "Range", 10) => Some(self.range),
            (2, "PerSpace", 1) => Some(0.35),
            (2, "PerSpace", 5) => Some(0.45),
            (2, "PerSpace", 6) => Some(0.25),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        match (table, column, row) {
            (2, "CombatModelTree", _) => Some("combat_humanoid".into()),
            (crate::tables::anim_base::ID, "AnimName", crate::game::swing::AIM) => Some("aim".into()),
            (crate::tables::anim_base::ID, "AnimName", crate::game::swing::FIRE) => Some("fire".into()),
            _ => None,
        }
    }
}

pub(crate) const KIT: Kit = Kit { range: 45.0 };

/// `attack_start` over `data` of `attacker`'s attack at `target`, the command `command`: the attack's order and its
/// approach's timeout (`Commands::AttackStart` 0x00742FD0).
pub(crate) fn start_with(
    w: &mut World,
    data: &dyn Data,
    attacker: u32,
    target: u32,
    command: &CommandData,
) -> Option<(crate::game::swing::AttackOrder, Option<f32>)> {
    use crate::game::carry_out::SubAction;
    let command = CommandData {
        objects: vec![target],
        ..command.clone()
    };
    let steps = crate::game::swing::attack_start(w, data, attacker, &command);
    let [walk, prepare] = steps.as_slice() else {
        assert!(steps.is_empty());
        return None;
    };
    let timeout = match &walk.action {
        SubAction::ApproachRanged(w) => w.timeout,
        SubAction::ApproachMelee(w) => w.timeout,
        _ => unreachable!(),
    };
    let SubAction::AttackPrepare(order) = prepare.action else {
        unreachable!()
    };
    Some((order, timeout))
}
